//! Declarative standalone [`Popup`] widget bound to a two-way `is_open` and
//! anchored to a view (equivalent to MewUI's `Controls/Popup`).
//!
//! To open a popup from an event handler instead, use `Cx::popup`. See `crates/sagui/docs/popups.md`.

use rustc_hash::FxHashSet;
use sagui_core::event::{Key, Modifiers};
use sagui_core::geometry::{BoxConstraints, Rect, Size};
use sagui_core::held::RcFn;
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, Bind, Binding, RwSignal, signal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{
    Align, Anchor, CloseReason, Cx, Dismiss, NodeFlags, PopupFocus, PopupHandle, PopupOptions,
    Side, TreeLayoutCx, UiTree, View, Widget,
};
use smallvec::smallvec;
use std::cell::RefCell;
use std::rc::Rc;

/// The side of its anchor a [`Popup`] prefers.
pub type PopupPlacement = Side;

type CloseHandler = RcFn<dyn Fn(CloseReason)>;
type KeyHandler = Rc<RefCell<dyn FnMut(&mut Cx<'_>, Key, Modifiers) -> bool>>;

struct Settings {
    side: Side,
    align: Align,
    /// The theme's label gap away from the anchor until set.
    offset: Option<(f64, f64)>,
    match_width: bool,
    max_height: Option<f64>,
    focus: PopupFocus,
    dismiss: Dismiss,
    modal: bool,
    press_through: bool,
    on_close: Option<CloseHandler>,
    on_key: Option<KeyHandler>,
}

impl Settings {
    fn options(&self, default_gap: f64) -> PopupOptions {
        let default = match self.side {
            Side::Top | Side::Bottom => (0.0, default_gap),
            Side::Left | Side::Right => (default_gap, 0.0),
        };
        let (dx, dy) = self.offset.unwrap_or(default);
        let (gap, shift) = match self.side {
            Side::Top | Side::Bottom => (dy, dx),
            Side::Left | Side::Right => (dx, dy),
        };
        let mut options = PopupOptions::new()
            .side(self.side)
            .align(self.align)
            .gap(gap)
            .shift(shift)
            .focus(self.focus)
            .dismiss(self.dismiss)
            // With the focus kept on the anchor, Tab is how to get at what is in it.
            .tab_into();
        if self.match_width {
            options = options.match_width();
        }
        if let Some(height) = self.max_height {
            options = options.max_height(height);
        }
        if self.modal {
            options = options.modal();
        }
        if self.press_through {
            options = options.press_through();
        }
        if let Some(handler) = self.on_close.clone() {
            options = options.on_close(move |reason| handler(reason));
        }
        if let Some(handler) = self.on_key.clone() {
            options = options.on_key(move |cx, key, mods| (handler.borrow_mut())(cx, key, mods));
        }
        options
    }
}

pub struct Popup<A, C> {
    modifiers: sagui_core::tree::Modifiers,
    is_open: Binding<bool>,
    /// Gone with the scope that made the popup, and with it what an adapter reads.
    alive: RwSignal<()>,
    settings: Settings,
    anchor: A,
    content_builder: RcFn<dyn Fn() -> C>,
}

/// Creates a declarative `Popup` anchored to `anchor` that is open while `is_open`, a
/// signal or anything else that binds a `bool`, says so.
///
/// It follows the anchor, and closes when the anchor is scrolled out of view.
/// Dismissing it any other way (Escape, an outside click, a sibling popup replacing
/// it) sets `is_open` to false. Opening it closes other popups, except those
/// containing it. Defaults: below the anchor, a label gap away, focus stays where
/// it is.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn popup<A: View, C: View + 'static>(
    is_open: impl Bind<bool>,
    anchor: A,
    content_builder: impl Fn() -> C + 'static,
) -> Popup<A, C> {
    Popup {
        modifiers: Default::default(),
        is_open: is_open.bind(),
        alive: signal(()),
        settings: Settings {
            side: Side::Bottom,
            align: Align::Start,
            offset: None,
            match_width: false,
            max_height: None,
            focus: PopupFocus::KeepOwner,
            dismiss: Dismiss::Light,
            modal: false,
            press_through: false,
            on_close: None,
            on_key: None,
        },
        anchor,
        content_builder: RcFn::new(Rc::new(content_builder)),
    }
}

impl<A, C> Popup<A, C> {
    #[inline(never)]
    pub fn placement(mut self, placement: PopupPlacement) -> Self {
        self.settings.side = placement;
        self
    }

    /// Alignment along the anchor. Default: `Align::Start`.
    #[inline(never)]
    pub fn align(mut self, align: Align) -> Self {
        self.settings.align = align;
        self
    }

    /// Offset from the placed position. The part pointing away from the anchor is the
    /// gap to it and follows the popup when it flips. Default: the theme's
    /// `gap_label` away from the anchor.
    #[inline(never)]
    pub fn offset(mut self, dx: f64, dy: f64) -> Self {
        self.settings.offset = Some((dx, dy));
        self
    }

    /// Make the popup exactly as wide as its anchor.
    #[inline(never)]
    pub fn match_width(mut self) -> Self {
        self.settings.match_width = true;
        self
    }

    /// The tallest the popup may be. The window always limits it too.
    #[inline(never)]
    pub fn max_height(mut self, height: f64) -> Self {
        self.settings.max_height = Some(height);
        self
    }

    /// Where focus and keys go. Default: `PopupFocus::KeepOwner`.
    #[inline(never)]
    pub fn focus(mut self, focus: PopupFocus) -> Self {
        self.settings.focus = focus;
        self
    }

    /// What closes it. Default: `Dismiss::Light`.
    #[inline(never)]
    pub fn dismiss(mut self, dismiss: Dismiss) -> Self {
        self.settings.dismiss = dismiss;
        self
    }

    /// Block everything behind the popup while it is open.
    #[inline(never)]
    pub fn modal(mut self) -> Self {
        self.settings.modal = true;
        self
    }

    /// The outside press that closes the popup also reaches what is under it.
    /// See `PopupOptions::press_through`.
    #[inline(never)]
    pub fn press_through(mut self) -> Self {
        self.settings.press_through = true;
        self
    }

    /// Runs each time the popup closes, with the reason.
    #[inline(never)]
    pub fn on_close(mut self, handler: impl Fn(CloseReason) + 'static) -> Self {
        self.settings.on_close = Some(RcFn::new(Rc::new(handler)));
        self
    }

    /// The keys the popup takes while it is the topmost one: return `true` to take a
    /// key. See `PopupOptions::on_key`.
    #[inline(never)]
    pub fn on_key(
        mut self,
        handler: impl FnMut(&mut Cx<'_>, Key, Modifiers) -> bool + 'static,
    ) -> Self {
        self.settings.on_key = Some(Rc::new(RefCell::new(handler)));
        self
    }
}

/// Popup content that sets `is_open` back to false when its overlay is removed,
/// whatever removed it.
struct Dismissible<C>(RcFn<dyn Fn() -> C>, Binding<bool>, RwSignal<()>);

impl<C: View> View for Dismissible<C> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let Self(content, is_open, alive) = self;
        tree.mount(|tree| {
            reactive::on_cleanup(move || {
                if is_open.signal_alive().unwrap_or_else(|| alive.is_alive())
                    && is_open.get_untracked()
                {
                    is_open.set(false);
                }
            });
            content().build(tree)
        })
    }
}

struct PopupWidget<C> {
    is_open: Binding<bool>,
    alive: RwSignal<()>,
    cached_open: bool,
    settings: Settings,
    content_builder: RcFn<dyn Fn() -> C>,
    anchor: NodeId,
    handle: Option<PopupHandle>,
}

impl<A: View, C: View + 'static> Popup<A, C> {
    common_modifiers!(without max_height);
    common_height!();
    common_width!();
    common_size!();
}
impl<A: View, C: View + 'static> View for Popup<A, C> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = {
            let anchor = self.anchor.build(tree);
            tree.insert_widget(
                PopupWidget {
                    is_open: self.is_open,
                    alive: self.alive,
                    cached_open: false,
                    settings: self.settings,
                    content_builder: self.content_builder,
                    anchor,
                    handle: None,
                },
                smallvec![anchor],
            )
        };
        modifiers.apply(tree, id)
    }
}

impl<C: View + 'static> Widget for PopupWidget<C> {
    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (next, deps) = reactive::track_reads(|| self.is_open.get());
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
        let view = Dismissible(
            self.content_builder.clone(),
            self.is_open.clone(),
            self.alive,
        );
        let gap = f64::from(tree.theme().metrics.gap_label);
        self.handle = Some(tree.show_popup(
            Some(self_id),
            Anchor::Node(self.anchor),
            self.settings.options(gap),
            view,
        ));
        true
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        children
            .first()
            .map(|&c| cx.measure_child(c, constraints))
            .unwrap_or(Size::ZERO)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        if let Some(&c) = children.first() {
            cx.arrange_child(c, bounds);
        }
    }

    fn paint(&self, _cx: &mut PaintCx<'_>, _bounds: Rect, _state: NodeFlags) {}
}
