//! [`page_stack`]: pages on top of each other, with a way back.

use crate::chrome;
use crate::label::{IntoTextSource, TextSource};
use rustc_hash::FxHashSet;
use sagui_core::animation::Transition;
use sagui_core::event::{Event, Key, Modifiers, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::{Localization, Message};
use sagui_core::reactive::{self, RwSignal, signal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{ChildClip, Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::{SmallVec, smallvec};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

struct Entry {
    id: u64,
    title: Option<TextSource>,
    build: Box<dyn Fn(&mut UiTree) -> NodeId>,
}

/// The pages open in a [`page_stack`]. A copy refers to the same pages.
#[derive(Clone, Copy)]
pub struct Pages {
    open: RwSignal<Vec<Rc<Entry>>>,
}

impl Default for Pages {
    fn default() -> Self {
        Self::new()
    }
}

impl Pages {
    pub fn new() -> Self {
        Self {
            open: signal(Vec::new()),
        }
    }

    /// Opens a page over the current one, under a bar with `title` and a way back. The
    /// pages below keep their state.
    pub fn push<V: View>(self, title: impl IntoTextSource, page: impl Fn() -> V + 'static) {
        self.open_page(Some(title.into_text_source()), page);
    }

    /// Opens a page without a bar, which brings its own way back:
    /// [`pop`](Self::pop). The Back gesture works all the same.
    pub fn push_bare<V: View>(self, page: impl Fn() -> V + 'static) {
        self.open_page(None, page);
    }

    fn open_page<V: View>(self, title: Option<TextSource>, page: impl Fn() -> V + 'static) {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let entry = Rc::new(Entry {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            title,
            build: Box::new(move |tree| page().build(tree)),
        });
        self.open.update(|open| open.push(entry));
    }

    /// Goes back one page. Returns `false` on the first one.
    pub fn pop(self) -> bool {
        let any = self.open.with_untracked(|open| !open.is_empty());
        if any {
            self.open.update(|open| {
                open.pop();
            });
        }
        any
    }

    /// Goes back to the first page.
    pub fn pop_all(self) {
        if self.open.with_untracked(|open| !open.is_empty()) {
            self.open.set(Vec::new());
        }
    }

    /// How many pages are open over the first one.
    pub fn depth(self) -> usize {
        self.open.with(Vec::len)
    }
}

/// Shows `home`, and over it the pages opened with [`Pages::push`], one at a time.
///
/// Back closes the page on top: the Back gesture on a phone, the back button of a
/// mouse, Alt+Left, and the arrow in the page's bar. A page is built when it is opened
/// and dropped when it is closed.
///
/// ```
/// use sagui_widgets::{Pages, button, label, page_stack};
/// let pages = Pages::new();
/// let view = page_stack(
///     pages,
///     button("Details").on_click(move || pages.push("Details", || label("More here"))),
/// );
/// ```
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn page_stack<V: View>(pages: Pages, home: V) -> PageStack<V> {
    PageStack {
        modifiers: Default::default(),
        pages,
        home,
    }
}

/// The view made by [`page_stack`].
pub struct PageStack<V> {
    modifiers: sagui_core::tree::Modifiers,
    pages: Pages,
    home: V,
}

impl<V: View> PageStack<V> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}

impl<V: View> View for PageStack<V> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let home = self.home.build(tree);
        let pages = self.pages;
        let id = tree.insert_widget(
            Stack {
                pages,
                wanted: Vec::new(),
                mounted: Vec::new(),
                covered: Vec::new(),
                home,
                leaving: None,
                entering: false,
                slide: Transition::default(),
                step: 0,
                moving: false,
            },
            smallvec![home],
        );
        tree.on_back(
            id,
            move || pages.open.is_alive() && pages.open.with_untracked(|open| !open.is_empty()),
            move || {
                pages.pop();
            },
        );
        modifiers.apply(tree, id)
    }
}

struct Stack {
    pages: Pages,
    wanted: Vec<Rc<Entry>>,
    mounted: Vec<(u64, NodeId)>,
    /// What had the focus on each page when the next one covered it.
    covered: Vec<Option<(NodeId, bool)>>,
    home: NodeId,
    /// A closed page on its way out.
    leaving: Option<NodeId>,
    entering: bool,
    slide: Transition,
    /// Counts the movements, as the key of `slide`.
    step: u32,
    moving: bool,
}

impl Stack {
    /// The index of the page on top.
    fn top(&self) -> usize {
        self.mounted.len()
    }

    fn children(&self) -> SmallVec<[NodeId; 8]> {
        std::iter::once(self.home)
            .chain(self.mounted.iter().map(|&(_, node)| node))
            .chain(self.leaving)
            .collect()
    }
}

impl Widget for Stack {
    fn prefers_fill_width(&self) -> bool {
        true
    }

    fn hit_test_visible(&self) -> bool {
        false
    }

    fn is_child_visible(&self, index: usize) -> bool {
        index == self.top()
    }

    // The page below shows beside the one that slides.
    fn paints_hidden_child(&self, index: usize) -> bool {
        self.moving
            && if self.leaving.is_some() {
                index == self.top() + 1
            } else {
                index + 1 == self.top()
            }
    }

    fn child_clip(&self, bounds: Rect, _: usize) -> Option<ChildClip> {
        Some(ChildClip::rect(bounds))
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (wanted, deps) = reactive::track_reads(|| self.pages.open.get());
        let ids = |list: &[Rc<Entry>]| list.iter().map(|e| e.id).collect::<Vec<_>>();
        let changed = ids(&wanted) != ids(&self.wanted);
        self.wanted = wanted;
        (changed, deps)
    }

    fn update_dynamic_children(&mut self, tree: &mut UiTree, self_id: NodeId) -> bool {
        let same = self
            .mounted
            .iter()
            .zip(&self.wanted)
            .take_while(|((id, _), entry)| *id == entry.id)
            .count();
        if same == self.mounted.len() && same == self.wanted.len() {
            return false;
        }
        // The focus stays with the page it was on, and other parts of the window keep it.
        let moves_focus = tree.may_move_focus_in(self_id);
        let focus = tree.focus_now().filter(|_| moves_focus);
        let visible = focus.is_some_and(|(_, visible)| visible);
        self.covered.resize(self.mounted.len(), None);
        let mut returning = None;
        if self.wanted.len() > same {
            self.covered.truncate(same);
            self.covered.push(focus);
            self.covered.resize(self.wanted.len(), None);
        } else {
            returning = self.covered.get(same).copied().flatten();
            self.covered.truncate(same);
        }
        let closed = self.mounted.split_off(same);
        self.entering = self.wanted.len() > same;
        // Out it goes, unless another page comes in over it.
        self.leaving = closed
            .last()
            .map(|&(_, node)| node)
            .filter(|_| !self.entering);
        for entry in &self.wanted[same..] {
            let pages = self.pages;
            let node = tree.mount(|tree| {
                let mut children = SmallVec::new();
                if entry.title.is_some() {
                    children.push(tree.insert_widget(BackButton::new(pages), SmallVec::new()));
                }
                children.push((entry.build)(tree));
                tree.insert_widget(
                    Page {
                        title: entry.title.clone(),
                        shown: String::new(),
                        bar: 0.0,
                    },
                    children,
                )
            });
            self.mounted.push((entry.id, node));
        }
        // From the edge in, or from its place out.
        let from = if self.entering { 1.0 } else { 0.0 };
        self.slide.jump(self.step, from);
        self.step += 1;
        self.moving = true;
        tree.replace_children(self_id, self.children());
        if let Some(focus) = returning {
            if moves_focus {
                tree.give_focus_back(focus);
            }
        } else if moves_focus && let Some(&(_, page)) = self.mounted.last() {
            // To the content, or else to the way back.
            let parts = tree.children_of(page);
            for &part in parts.iter().rev() {
                if tree.focus_into(part, visible) {
                    break;
                }
            }
        }
        true
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        c: BoxConstraints,
    ) -> Size {
        let mut size = Size::ZERO;
        for (index, &child) in children.iter().enumerate() {
            if self.is_child_visible(index) || self.paints_hidden_child(index) {
                let own = cx.measure_child(child, BoxConstraints::loose(c.max));
                size.width = size.width.max(own.width);
                size.height = size.height.max(own.height);
            }
        }
        // A page is as large as its place, however little is on it.
        let fill = |max: f64, own: f64| if max.is_finite() { max } else { own };
        Size::new(
            fill(c.max.width, size.width),
            fill(c.max.height, size.height),
        )
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let top = self.top();
        // What had the focus is out of reach.
        for (index, &child) in children.iter().enumerate() {
            if index != top {
                cx.take_focus_from(child);
            }
        }
        let target = if self.entering { 0.0 } else { 1.0 };
        let time = cx.theme().motion.slide;
        let at = if self.moving {
            self.slide.toward(cx, self.step, target, time)
        } else {
            target
        };
        if self.moving && at == target {
            self.moving = false;
            cx.request_paint();
            if self.leaving.take().is_some() {
                cx.realize(self.children());
            }
        }
        let sliding = match self.leaving {
            Some(_) => top + 1,
            None if self.entering => top,
            None => usize::MAX,
        };
        for (index, &child) in children.iter().enumerate() {
            // One that was let go of just now is no longer there.
            if index > top && self.leaving.is_none() {
                continue;
            }
            if self.is_child_visible(index) || self.paints_hidden_child(index) {
                let shift = if index == sliding {
                    at * bounds.width()
                } else {
                    0.0
                };
                cx.arrange_child(child, bounds + sagui_core::geometry::Vec2::new(shift, 0.0));
            }
        }
        if self.moving {
            cx.request_paint();
        }
    }

    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}

    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, _: Rect, _: NodeFlags) -> Propagation {
        let back = match *event {
            Event::PointerDown {
                button: MouseButton::Back,
                ..
            } => true,
            Event::KeyDown { key, modifiers } => key == Key::Left && modifiers == Modifiers::ALT,
            _ => false,
        };
        if back && self.pages.pop() {
            cx.request_layout();
            return Propagation::Stop;
        }
        Propagation::Continue
    }
}

/// One page over the first: its bar with the way back, if it has one, and its content.
struct Page {
    title: Option<TextSource>,
    shown: String,
    /// Height of the bar.
    bar: f64,
}

impl Widget for Page {
    fn debug_name(&self) -> &'static str {
        "page"
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let (title, deps) = reactive::track_reads(|| {
            self.title
                .as_ref()
                .map(TextSource::eval)
                .unwrap_or_default()
        });
        let changed = title != self.shown;
        self.shown = title;
        (changed, deps)
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        c: BoxConstraints,
    ) -> Size {
        let metrics = cx.theme().metrics;
        self.bar = if self.title.is_some() {
            f64::from(metrics.control_height + metrics.gap_label * 2.0)
        } else {
            0.0
        };
        let room = Size::new(c.max.width, (c.max.height - self.bar).max(0.0));
        let content = children[children.len() - 1];
        let own = cx.measure_child(content, BoxConstraints::loose(room));
        Size::new(own.width, own.height + self.bar)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let top = (bounds.y0 + self.bar).min(bounds.y1);
        let rect = Rect::new(bounds.x0, top, bounds.x1, bounds.y1);
        if let &[back, _] = children {
            let square = Size::new(self.bar, self.bar);
            cx.measure_child(back, BoxConstraints::tight(square));
            cx.arrange_child(back, Rect::from_origin_size(bounds.origin(), square));
        }
        let content = children[children.len() - 1];
        cx.measure_child(content, BoxConstraints::loose(rect.size()));
        cx.arrange_child(content, rect);
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _: NodeFlags) {
        let theme = *cx.theme();
        let c = theme.colors;
        // Covers the page it slides over.
        cx.fill_rect(bounds, c.window);
        if self.title.is_none() {
            return;
        }
        let x = bounds.x0 + self.bar;
        let text = Rect::new(x, bounds.y0, bounds.x1 - 8.0, bounds.y0 + self.bar);
        cx.with_clip(text, |cx| {
            let (title, y) = (self.shown.clone(), text.center().y);
            chrome::text(cx, title, x, y, theme.typography.heading, c.text);
        });
        let line = bounds.y0 + self.bar - 0.5;
        cx.draw_line(
            Point::new(bounds.x0, line),
            Point::new(bounds.x1, line),
            c.hairline,
            1.0,
        );
    }

    #[cfg(feature = "a11y")]
    fn semantic_children(&self, bounds: Rect) -> Vec<sagui_core::tree::SemanticChild> {
        use sagui_core::accesskit::{Node, Role};
        if self.title.is_none() {
            return Vec::new();
        }
        let mut heading = Node::new(Role::Heading);
        heading.set_label(self.shown.clone());
        let rest = Rect::new(
            bounds.x0 + self.bar,
            bounds.y0,
            bounds.x1,
            bounds.y0 + self.bar,
        );
        vec![sagui_core::tree::SemanticChild::new("title", rest, heading)]
    }
}

/// The arrow in the bar of a page.
struct BackButton {
    pages: Pages,
    #[cfg_attr(not(feature = "a11y"), allow(dead_code))]
    name: String,
    pressed: bool,
}

impl BackButton {
    fn new(pages: Pages) -> Self {
        Self {
            pages,
            name: String::new(),
            pressed: false,
        }
    }
}

impl Widget for BackButton {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn localization_changed(&mut self, localization: &Localization) {
        self.name = localization.message(Message::Back).to_string();
    }

    fn measure(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], c: BoxConstraints) -> Size {
        c.min
    }

    fn arrange(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], _: Rect) {}

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        if self.pressed {
            let round = chrome::rounded(bounds.inset(-4.0), theme.button.radius);
            cx.fill_rounded_rect(round, theme.colors.pressed);
        }
        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            chrome::focus_ring(cx, bounds.inset(-6.0), theme.button.radius);
        }
        let icon = f64::from(theme.metrics.icon_size);
        let ink = if state.contains(NodeFlags::DISABLED) {
            theme.colors.disabled_text
        } else {
            theme.colors.text
        };
        crate::icons::draw_arrow_left(cx, bounds.center(), icon, ink);
    }

    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, bounds: Rect, _: NodeFlags) -> Propagation {
        match *event {
            Event::PointerDown {
                button: MouseButton::Left,
                ..
            } => self.pressed = true,
            Event::PointerUp { pos, .. } if self.pressed => {
                self.pressed = false;
                if bounds.contains(pos) {
                    self.pages.pop();
                }
            }
            Event::PointerCancel if self.pressed => self.pressed = false,
            Event::KeyDown {
                key: Key::Enter | Key::Space,
                modifiers,
            } if modifiers.is_empty() => {
                self.pages.pop();
            }
            _ => return Propagation::Continue,
        }
        cx.request_paint();
        Propagation::Stop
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
        _: &mut Cx<'_>,
        request: &sagui_core::accesskit::ActionRequest,
        _: Rect,
        _: NodeFlags,
    ) {
        if request.action == sagui_core::accesskit::Action::Click {
            self.pages.pop();
        }
    }
}
