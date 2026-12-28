//! Smaller pieces: section titles, what lies under a header or a footer, and the
//! name beside a folded destination.

use crate::chrome;
use crate::label::TextSource;
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::NodeId;
use sagui_core::reactive::{self, RwSignal};
use sagui_core::render::{FLOATING_SHADOW, PaintCx};
use sagui_core::style::FontWeight;
use sagui_core::timer::{Debounced, debounce};
use sagui_core::tree::{
    Anchor, Cx, NodeFlags, PopupFocus, PopupHandle, Side, TreeLayoutCx, UiTree, View, Widget,
};
use smallvec::SmallVec;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// A titled group of destinations.
pub(super) struct Section {
    pub title: TextSource,
    pub paint: fn(&mut PaintCx<'_>, Rect, &str),
}

impl Section {
    pub fn new(title: TextSource) -> Self {
        Self {
            title,
            paint: paint_title,
        }
    }
}

fn paint_title(cx: &mut PaintCx<'_>, rect: Rect, title: &str) {
    let theme = *cx.theme();
    let mut style = theme.typography.caption;
    style.weight = FontWeight::Semibold;
    cx.with_clip(rect, |cx| {
        let line = f64::from(style.line_height);
        let y = rect.y1 - f64::from(theme.metrics.gap_label) - line * 0.5;
        chrome::text(cx, title, rect.x0, y, style, theme.colors.muted);
    });
}

/// What the backdrop has to know of the pane.
#[derive(Default)]
pub(super) struct Shade {
    pub open: Cell<bool>,
    pub view_width: Cell<f64>,
}

/// Makes the backdrop.
pub(super) type Backdrop = fn(&mut UiTree, Rc<Shade>) -> NodeId;

/// The surface of the pane, under the header and the footer and over the page.
pub(super) fn backdrop(tree: &mut UiTree, shade: Rc<Shade>) -> NodeId {
    tree.insert_widget(BackdropWidget(shade), SmallVec::new())
}

/// As wide as the pane.
struct BackdropWidget(Rc<Shade>);

impl BackdropWidget {
    fn whole(&self, pane: Rect) -> Rect {
        let width = self.0.view_width.get().max(pane.width());
        Rect::new(pane.x0, pane.y0, pane.x0 + width, pane.y1)
    }
}

impl Widget for BackdropWidget {
    fn hit_test_visible(&self) -> bool {
        false
    }

    fn measure(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], c: BoxConstraints) -> Size {
        c.min
    }

    fn paint_bounds(&self, bounds: Rect) -> Rect {
        self.whole(bounds)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _: NodeFlags) {
        let c = cx.theme().colors;
        if self.0.open.get() {
            cx.fill_rect(self.whole(bounds), c.scrim);
        }
        if bounds.width() > 0.5 {
            cx.fill_rect(bounds, c.surface);
            cx.draw_line(
                Point::new(bounds.x1, bounds.y0),
                Point::new(bounds.x1, bounds.y1),
                c.hairline,
                1.0,
            );
        }
    }
}

/// How long the pointer rests on a folded destination before its name shows.
const TIP_PAUSE: Duration = Duration::from_millis(500);

/// The name of a folded destination, shown beside it after a pause.
pub(super) struct Tip {
    /// The row waited on or shown.
    row: Option<usize>,
    wait: Debounced,
    due: Rc<Cell<bool>>,
    /// Written when the wait ends, which wakes a sleeping host.
    wake: RwSignal<u32>,
    open: Option<PopupHandle>,
}

impl Tip {
    /// Call inside the scope of the widget.
    pub fn new() -> Self {
        let due = Rc::new(Cell::new(false));
        let wake = reactive::signal(0u32);
        let ready = due.clone();
        Self {
            row: None,
            wait: debounce(TIP_PAUSE, move || {
                ready.set(true);
                wake.update(|n| *n = n.wrapping_add(1));
            }),
            due,
            wake,
            open: None,
        }
    }

    pub fn watch(&self) {
        self.wake.get();
    }

    pub fn is_due(&self) -> bool {
        self.due.get()
    }

    /// The pointer or the highlight is on `row`, or on none.
    pub fn over(&mut self, cx: &mut Cx<'_>, row: Option<usize>) {
        if row == self.row {
            return;
        }
        self.hide(cx);
        self.row = row;
        if row.is_some() {
            self.wait.call();
        }
    }

    /// The row whose name should be opened now.
    pub fn take_due(&mut self) -> Option<usize> {
        self.due.take().then_some(self.row).flatten()
    }

    pub fn open(&mut self, cx: &mut Cx<'_>, name: String, beside: Rect, gap: f64) {
        let popup = cx
            .popup(TipText(name))
            .anchor(Anchor::Rect(beside))
            .side(Side::Right)
            .gap(gap)
            .focus(PopupFocus::None)
            .open();
        self.open = Some(popup);
    }

    pub fn hide(&mut self, cx: &mut Cx<'_>) {
        self.row = None;
        self.due.set(false);
        self.wait.cancel();
        if let Some(popup) = self.open.take() {
            cx.close_popup_of(popup);
        }
    }
}

struct TipText(String);

impl View for TipText {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(self, SmallVec::new())
    }
}

/// Looks like any tooltip, and takes no input.
impl Widget for TipText {
    fn blocks_outside_press(&self) -> bool {
        false
    }

    fn hit_test_visible(&self) -> bool {
        false
    }

    fn measure(&mut self, cx: &mut TreeLayoutCx<'_>, _: &[NodeId], c: BoxConstraints) -> Size {
        let theme = cx.theme();
        let pad = f64::from(theme.floating.padding);
        let caption = theme.typography.caption;
        let text = chrome::measure(cx, &self.0, caption).width;
        c.constrain(Size::new(
            text.ceil() + pad * 4.0,
            f64::from(caption.line_height) + pad * 2.0,
        ))
    }

    fn paint_bounds(&self, bounds: Rect) -> Rect {
        bounds.inflate(FLOATING_SHADOW, FLOATING_SHADOW)
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _: NodeFlags) {
        cx.draw_floating(bounds);
        let theme = *cx.theme();
        let x = bounds.x0 + f64::from(theme.floating.padding) * 2.0;
        let caption = theme.typography.caption;
        chrome::text(
            cx,
            self.0.as_str(),
            x,
            bounds.center().y,
            caption,
            theme.colors.text,
        );
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Tooltip);
        node.set_label(self.0.clone());
        Some(node)
    }
}
