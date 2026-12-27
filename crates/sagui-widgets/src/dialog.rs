//! [`dialog`]: a modal layer inside the window.

use crate::label::{IntoTextSource, TextSource, label};
use crate::scroll::scroll_viewer;
use crate::stack::vstack;
use rustc_hash::FxHashSet;
use sagui_core::animation::Transition;
use sagui_core::event::{Event, Key, Propagation};
use sagui_core::geometry::{BoxConstraints, Insets, Point, Rect, Size};
use sagui_core::held::RcFn;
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
    content: RcFn<dyn Fn() -> V>,
    title: Option<TextSource>,
    width: Option<f64>,
    sheet: Option<bool>,
    /// A press beside it closes it.
    light: bool,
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
/// On a phone it is a sheet that comes from the bottom of the window. Pulling it down
/// closes it as Escape does.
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
        content: RcFn::new(Rc::new(content)),
        title: None,
        width: None,
        sheet: None,
        light: false,
        handlers: Handlers::default(),
    }
}

/// A [`dialog`] that is a sheet at the bottom of the window whatever its size, and that a
/// press beside it closes: for choices and details that come and go easily.
///
/// ```ignore
/// bottom_sheet(open, move || button("Share").on_click(move || open.set(false)))
/// ```
pub fn bottom_sheet<V: View + 'static>(
    open: impl Bind<bool>,
    content: impl Fn() -> V + 'static,
) -> Dialog<V> {
    let mut sheet = dialog(open, content);
    sheet.light = true;
    sheet.sheet(true)
}

impl<V> Dialog<V> {
    /// Shown above the content and used as the dialog's accessible name.
    #[inline(never)]
    pub fn title(mut self, title: impl IntoTextSource) -> Self {
        self.title = Some(title.into_text_source());
        self
    }

    /// The width of the dialog's surface. Default 360 at the comfortable density,
    /// less in a narrower window.
    #[inline(never)]
    pub fn width(mut self, width: f64) -> Self {
        self.width = Some(width);
        self
    }

    /// Whether it is a sheet at the bottom of the window. By itself a [`dialog`] is one on
    /// a phone: in a window narrower than 600 DIP with a theme of touch density. The
    /// screen having touch does not matter.
    #[inline(never)]
    pub fn sheet(mut self, sheet: bool) -> Self {
        self.sheet = Some(sheet);
        self
    }

    /// Asked when the user presses Escape. Return `false` to stay open, for example
    /// to confirm that unsaved changes may be lost. Closing by setting `open` to false
    /// does not ask.
    #[inline(never)]
    pub fn on_close_request(mut self, guard: impl FnMut() -> bool + 'static) -> Self {
        self.handlers.guard = Some(Rc::new(RefCell::new(guard)));
        self
    }

    /// Runs when Enter is pressed and the focused control does not use it. It closes
    /// the dialog only if it sets `open` to false.
    #[inline(never)]
    pub fn default_action(mut self, action: impl FnMut(&mut Cx<'_>) + 'static) -> Self {
        self.handlers.default_action = Some(Rc::new(RefCell::new(action)));
        self
    }

    /// Runs when Escape closes the dialog.
    #[inline(never)]
    pub fn cancel(mut self, action: impl FnMut(&mut Cx<'_>) + 'static) -> Self {
        self.handlers.cancel = Some(Rc::new(RefCell::new(action)));
        self
    }
}

impl<V: View + 'static> View for Dialog<V> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(
            Host {
                open: self.open,
                alive: self.alive,
                content: RcFn::new(Rc::new(move |tree| (self.content)().build(tree))),
                title: self.title,
                width: self.width,
                sheet: self.sheet,
                light: self.light,
                handlers: self.handlers,
                cached_open: false,
                handle: None,
            },
            SmallVec::new(),
        )
    }
}

/// Sits where the dialog was declared and opens its overlay.
struct Host {
    open: Binding<bool>,
    alive: RwSignal<()>,
    content: Build,
    title: Option<TextSource>,
    width: Option<f64>,
    sheet: Option<bool>,
    light: bool,
    handlers: Handlers,
    cached_open: bool,
    handle: Option<PopupHandle>,
}

/// Builds the content of a dialog, whose type only this knows.
type Build = RcFn<dyn Fn(&mut UiTree) -> NodeId>;

impl Widget for Host {
    fn is_collapsed(&self) -> bool {
        true
    }

    fn hit_test_visible(&self) -> bool {
        false
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (next, deps) = reactive::track_reads(|| self.open.get());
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
        let (open, alive) = (self.open.clone(), self.alive);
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
            alive,
            open: self.open.clone(),
            content: self.content.clone(),
            title: self.title.clone(),
            width: self.width,
            sheet: self.sheet,
            light: self.light,
            handlers: self.handlers.clone(),
        };
        self.handle = Some(tree.show_popup(Some(self_id), Point::ORIGIN, options, content));
        true
    }

    fn measure(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], c: BoxConstraints) -> Size {
        c.constrain(Size::ZERO)
    }

    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}
}

/// Sets `open` back to false when the content that shows it goes, which is
/// the only notice there is when a popup under this one closes it: the close
/// handler runs after the views around are gone. `alive` lives and dies with
/// the place that declared the dialog, and `open` cannot be read after it.
pub(crate) fn close_with_content(open: Binding<bool>, alive: RwSignal<()>) {
    reactive::on_cleanup(move || {
        if alive.is_alive() && reactive::untracked(|| open.get()) {
            open.set(false);
        }
    });
}

struct Content {
    alive: RwSignal<()>,
    open: Binding<bool>,
    content: Build,
    title: Option<TextSource>,
    width: Option<f64>,
    sheet: Option<bool>,
    /// A press beside it closes it.
    light: bool,
    handlers: Handlers,
}

struct Built(NodeId);
impl View for Built {
    fn build(self, _: &mut UiTree) -> NodeId {
        self.0
    }
}

impl View for Content {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.mount(|tree| {
            close_with_content(self.open.clone(), self.alive);
            let outer = BUILDING.replace(true);
            let outer_offer = OFFERED.take();
            let body = (self.content)(tree);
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
            let is_sheet = Rc::new(Cell::new(false));
            let surface = tree.insert_widget(
                Surface {
                    is_sheet: is_sheet.clone(),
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
                    sheet: self.sheet,
                    light: self.light,
                    is_sheet,
                    pulled: 0.0,
                    held: false,
                    slide: Transition::default(),
                    step: 0,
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
    sheet: Option<bool>,
    light: bool,
    is_sheet: Rc<Cell<bool>>,
    /// How far a finger has pulled the sheet down.
    pulled: f64,
    held: bool,
    slide: Transition,
    step: u32,
}

/// The widest a sheet gets.
const SHEET: f64 = 640.0;

impl Backdrop {
    /// Closes the dialog if it agrees, as the user asked.
    fn dismiss(&mut self, cx: &mut Cx<'_>) -> bool {
        let guard = self.handlers.guard.as_ref();
        if !guard.is_none_or(|guard| (guard.borrow_mut())()) {
            return false;
        }
        if let Some(cancel) = &self.handlers.cancel {
            (cancel.borrow_mut())(cx);
        }
        self.open.set(false);
        true
    }
}

impl Widget for Backdrop {
    fn touch_info(&self, _: Rect) -> sagui_core::tree::TouchInfo {
        sagui_core::tree::TouchInfo::default().pans([false, false, false, self.is_sheet.get()])
    }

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
        let sheet = self.sheet.unwrap_or_else(|| cx.is_phone());
        self.is_sheet.set(sheet);
        let (width, height) = if sheet {
            // On a phone it goes from edge to edge, whatever width it has elsewhere.
            let width = self.width.filter(|_| window.width >= SHEET);
            let width = width.unwrap_or(SHEET).min(window.width);
            (width, window.height * 0.92)
        } else {
            (width, height)
        };
        let size = cx.measure_child(
            children[0],
            BoxConstraints::new(Size::new(width, 0.0), Size::new(width, height)),
        );
        self.surface = Rect::from_origin_size(Point::ORIGIN, size);
        window
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let size = self.surface.size();
        let mut origin = Point::new(
            bounds.x0 + ((bounds.width() - size.width) * 0.5).max(0.0),
            bounds.y0 + ((bounds.height() - size.height) * 0.5).max(0.0),
        );
        if self.is_sheet.get() {
            if self.step == 0 {
                // It comes from below the window.
                self.slide.jump(0, size.height);
                self.step = 1;
            }
            let down = if self.held {
                self.pulled
            } else {
                let time = cx.theme().motion.slide;
                self.slide.toward(cx, self.step, 0.0, time)
            };
            origin.y = bounds.y1 - size.height + down;
        }
        self.surface = Rect::from_origin_size(origin, size);
        cx.arrange_child(children[0], self.surface);
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _: NodeFlags) {
        cx.fill_rect(bounds, cx.theme().colors.scrim);
    }

    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, _: Rect, _: NodeFlags) -> Propagation {
        match *event {
            Event::PointerDown { pos, .. } if self.light && !self.surface.contains(pos) => {
                self.dismiss(cx);
                return Propagation::Stop;
            }
            // What the content had no use for, being at its start.
            Event::PointerPan {
                delta_x, delta_y, ..
            } if self.held || self.is_sheet.get() && delta_y > delta_x.abs() && !cx.is_fling() => {
                if !self.held {
                    self.held = true;
                    cx.capture_pan();
                }
                self.pulled = (self.pulled + delta_y).max(0.0);
                cx.request_layout();
                return Propagation::Stop;
            }
            Event::PanEnd { .. } | Event::PointerCancel if self.held => {
                self.held = false;
                self.slide.jump(self.step, self.pulled);
                self.step += 1;
                let far = self.pulled > self.surface.height() * 0.3;
                self.pulled = 0.0;
                if let Event::PanEnd { velocity_y, .. } = *event
                    && (velocity_y > 700.0 || far && velocity_y > -200.0)
                {
                    self.dismiss(cx);
                }
                cx.request_layout();
                return Propagation::Stop;
            }
            _ => {}
        }
        let Event::KeyDown { key, modifiers } = *event else {
            return Propagation::Continue;
        };
        match key {
            Key::Escape => {
                self.dismiss(cx);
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

/// Room over the content of a sheet for the bar that says it can be pulled.
const GRIP: f64 = 14.0;

struct Surface {
    is_sheet: Rc<Cell<bool>>,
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
        if !self.is_sheet.get() {
            return cx.measure_child(children[0], c);
        }
        let max = Size::new(c.max.width, (c.max.height - GRIP).max(0.0));
        let size = cx.measure_child(children[0], BoxConstraints::new(c.min.min(max), max));
        Size::new(size.width, size.height + GRIP)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let grip = if self.is_sheet.get() { GRIP } else { 0.0 };
        let top = bounds.y0 + grip;
        let rect = Rect::new(bounds.x0, top, bounds.x1, bounds.y1.max(top));
        cx.arrange_child(children[0], rect);
    }

    fn paint_bounds(&self, bounds: Rect) -> Rect {
        bounds.inflate(crate::chrome::SHADOW, crate::chrome::SHADOW)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _: NodeFlags) {
        if !self.is_sheet.get() {
            crate::chrome::floating(cx, bounds);
            return;
        }
        // Its lower corners are below the window.
        let theme = *cx.theme();
        let below = f64::from(theme.floating.sheet_radius) + 2.0;
        let rect = Rect::new(bounds.x0, bounds.y0, bounds.x1, bounds.y1 + below);
        cx.draw_floating_with(rect, theme.floating.sheet_radius);
        let grip = Point::new(bounds.center().x, bounds.y0 + GRIP * 0.6);
        let grip = Rect::from_center_size(grip, (36.0, 4.0));
        cx.fill_rounded_rect(
            crate::chrome::rounded(grip, grip.height() as f32 * 0.5),
            theme.colors.track,
        );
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
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn dialog_buttons<T: ViewTuple>(buttons: T) -> DialogButtons {
    DialogButtons {
        modifiers: Default::default(),
        buttons: buttons.into_children(),
    }
}

/// The view made by [`dialog_buttons`].
pub struct DialogButtons {
    modifiers: sagui_core::tree::Modifiers,
    buttons: Vec<sagui_core::tree::AnyView>,
}

impl DialogButtons {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}

impl View for DialogButtons {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let children = sagui_core::tree::build_children(self.buttons, tree);
        let id = tree.insert_widget(
            ButtonRow {
                sizes: SmallVec::new(),
                stacked: false,
            },
            children,
        );
        self.modifiers.apply(tree, id)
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
