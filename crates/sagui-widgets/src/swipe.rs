//! [`swipe_actions`]: actions beside a row, uncovered by swiping it.

use crate::chrome;
use crate::label::{IntoTextSource, TextSource};
use crate::menu::{IntoItemIcon, ItemIcon, MenuItem, popup_menu};
use rustc_hash::FxHashSet;
use sagui_core::animation::Transition;
use sagui_core::event::{Event, Key, Modifiers, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Rect, Size, Vec2};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive::{self, RwSignal, signal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{ChildClip, Cx, Haptic, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::smallvec;
use std::cell::RefCell;
use std::rc::Rc;

/// One action of [`swipe_actions`].
pub struct SwipeAction {
    title: TextSource,
    icon: Option<ItemIcon>,
    danger: bool,
    run: Rc<RefCell<dyn FnMut()>>,
}

/// An action named `title`.
pub fn swipe_action(title: impl IntoTextSource, run: impl FnMut() + 'static) -> SwipeAction {
    SwipeAction {
        title: title.into_text_source(),
        icon: None,
        danger: false,
        run: Rc::new(RefCell::new(run)),
    }
}

impl SwipeAction {
    /// Drawn over the title.
    #[inline(never)]
    pub fn icon(mut self, icon: impl IntoItemIcon) -> Self {
        self.icon = Some(icon.into_item_icon());
        self
    }

    /// Shows that the action removes something.
    #[inline(never)]
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
}

/// Uncovers actions beside `view`, usually a row of a list, when a finger swipes it.
/// Swiping most of the way runs the outermost one at once.
///
/// The same actions are in a menu that the right mouse button opens, or the menu key and
/// Shift+F10 where something in the view has the focus. Screen readers get them as buttons.
///
/// ```
/// use sagui_widgets::{label, swipe_action, swipe_actions};
/// let row = swipe_actions(label("Message")).trailing([swipe_action("Delete", || {}).danger()]);
/// ```
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn swipe_actions<V: View>(view: V) -> SwipeActions {
    SwipeActions {
        modifiers: Default::default(),
        view: view.into_child(),
        leading: Vec::new(),
        trailing: Vec::new(),
    }
}

/// The view made by [`swipe_actions`].
pub struct SwipeActions {
    modifiers: sagui_core::tree::Modifiers,
    view: sagui_core::tree::AnyView,
    leading: Vec<SwipeAction>,
    trailing: Vec<SwipeAction>,
}

impl SwipeActions {
    /// Uncovered by swiping to the right. The first is at the edge.
    #[inline(never)]
    pub fn leading(mut self, actions: impl IntoIterator<Item = SwipeAction>) -> Self {
        self.leading = actions.into_iter().collect();
        self
    }

    /// Uncovered by swiping to the left. The last is at the edge.
    #[inline(never)]
    pub fn trailing(mut self, actions: impl IntoIterator<Item = SwipeAction>) -> Self {
        self.trailing = actions.into_iter().collect();
        self
    }
}

impl SwipeActions {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}

impl View for SwipeActions {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let child = self.view.build(tree);
        let split = self.leading.len();
        self.leading.append(&mut self.trailing);
        let id = tree.insert_widget(
            Swipe {
                titles: vec![String::new(); self.leading.len()],
                widths: Vec::new(),
                actions: self.leading,
                split,
                offset: 0.0,
                held: false,
                far: false,
                slide: Transition::default(),
                step: 0,
                shown: 0.0,
                cell: 0.0,
                pressed: None,
                place: signal(None),
                closed: false,
            },
            smallvec![child],
        );
        self.modifiers.apply(tree, id)
    }
}

struct Swipe {
    /// Those on the left, from the edge in, then those on the right, up to the edge.
    actions: Vec<SwipeAction>,
    titles: Vec<String>,
    widths: Vec<f64>,
    split: usize,
    /// Where the view is going, to the right.
    offset: f64,
    held: bool,
    /// Letting go now runs the outermost action.
    far: bool,
    slide: Transition,
    step: u32,
    /// Where the view is on screen.
    shown: f64,
    /// Width of one action.
    cell: f64,
    pressed: Option<usize>,
    /// The row was opened for the item there was at this count of changes.
    place: RwSignal<Option<Place>>,
    /// Another item came: it closes without a movement.
    closed: bool,
}

/// See [`TouchInfo::places`](sagui_core::tree::TouchInfo::places).
#[derive(Clone, Copy)]
struct Place(RwSignal<u64>, u64);

impl Place {
    fn now(cx: &Cx<'_>) -> Option<Self> {
        let count = cx.places()?;
        Some(Self(count, count.get_untracked()))
    }

    fn has_changed(self) -> bool {
        self.0.is_alive() && self.0.get() != self.1
    }
}

impl Swipe {
    /// Room the actions of the side take, uncovered by a movement of this sign.
    fn room(&self, offset: f64) -> f64 {
        let count = if offset > 0.0 {
            self.split
        } else {
            self.actions.len() - self.split
        };
        count as f64 * self.cell
    }

    fn outermost(&self, offset: f64) -> usize {
        if offset > 0.0 {
            0
        } else {
            self.actions.len().saturating_sub(1)
        }
    }

    /// Where action `i` is with the view moved by `shown`.
    fn action_rect(&self, bounds: Rect, i: usize, shown: f64) -> Rect {
        let width = shown.abs();
        let (first, count) = if i < self.split {
            (0, self.split)
        } else {
            (self.split, self.actions.len() - self.split)
        };
        let origin = if i < self.split {
            bounds.x0
        } else {
            bounds.x1 - width
        };
        // Pulled further than they need, they share the room.
        let cell = width / count.max(1) as f64;
        let x = origin + (i - first) as f64 * cell;
        if self.far && i == self.outermost(shown) {
            return Rect::new(origin, bounds.y0, origin + width, bounds.y1);
        }
        Rect::new(x, bounds.y0, x + cell, bounds.y1)
    }

    fn uncovered(&self) -> std::ops::Range<usize> {
        if self.shown > 0.5 {
            0..self.split
        } else if self.shown < -0.5 {
            self.split..self.actions.len()
        } else {
            0..0
        }
    }

    fn go(&mut self, cx: &mut Cx<'_>, offset: f64) {
        self.offset = offset;
        self.step += 1;
        cx.request_layout();
    }

    /// For those who do not swipe.
    fn open_menu(&self, cx: &mut Cx<'_>, at: sagui_core::geometry::Point) {
        let place = Place::now(cx);
        let items = self
            .actions
            .iter()
            .zip(&self.titles)
            .map(|(action, title)| {
                let run = action.run.clone();
                MenuItem::action(title.clone(), move |_| {
                    if !place.is_some_and(Place::has_changed) {
                        (run.borrow_mut())();
                    }
                })
            });
        let menu = popup_menu(items.collect::<Vec<_>>());
        cx.popup(menu).anchor(at).gap(0.0).open();
    }

    fn run(&mut self, cx: &mut Cx<'_>, i: usize) {
        self.far = false;
        self.go(cx, 0.0);
        (self.actions[i].run.borrow_mut())();
    }
}

impl Widget for Swipe {
    fn touch_info(&self, _: Rect) -> sagui_core::tree::TouchInfo {
        let open = self.offset != 0.0;
        sagui_core::tree::TouchInfo::default().pans([
            open || self.room(-1.0) > 0.0,
            open || self.room(1.0) > 0.0,
            false,
            false,
        ])
    }

    // Open, everything here is for the actions, or closes them.
    fn hit_test_overlay(&self, bounds: Rect, pos: sagui_core::geometry::Point) -> bool {
        self.offset != 0.0 && !self.held && bounds.contains(pos)
    }

    fn child_clip(&self, bounds: Rect, _: usize) -> Option<ChildClip> {
        (self.shown != 0.0).then(|| {
            // The view may have no background of its own, so it does not lie over them.
            let (x0, x1) = if self.shown > 0.0 {
                (bounds.x0 + self.shown, bounds.x1)
            } else {
                (bounds.x0, bounds.x1 + self.shown)
            };
            ChildClip::rect(Rect::new(x0.min(x1), bounds.y0, x1.max(x0), bounds.y1))
        })
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let mut changed = false;
            for (title, action) in self.titles.iter_mut().zip(&self.actions) {
                let next = action.title.eval();
                changed |= *title != next;
                *title = next;
            }
            if self.place.get().is_some_and(Place::has_changed) {
                self.place.set(None);
                (self.offset, self.held, self.far) = (0.0, false, false);
                self.pressed = None;
                self.closed = true;
                changed = true;
            }
            changed
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        c: BoxConstraints,
    ) -> Size {
        let theme = *cx.theme();
        self.widths = self
            .titles
            .iter()
            .map(|title| chrome::measure(cx, title, theme.typography.label).width)
            .collect();
        let widest = self.widths.iter().copied().fold(0.0, f64::max);
        let pad = f64::from(theme.button.padding_x);
        self.cell = (widest + pad * 2.0).max(f64::from(theme.metrics.control_height) * 1.5);
        cx.measure_wrapped(children, c)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let shown = if self.held || std::mem::take(&mut self.closed) {
            self.slide.jump(self.step, self.offset);
            self.offset
        } else {
            let time = cx.theme().motion.slide;
            self.slide.toward(cx, self.step, self.offset, time)
        };
        if shown != self.shown {
            self.shown = shown;
            cx.request_paint();
        }
        cx.arrange_child(children[0], bounds + Vec2::new(shown, 0.0));
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _: NodeFlags) {
        let range = self.uncovered();
        if range.is_empty() {
            return;
        }
        let theme = *cx.theme();
        let c = theme.colors;
        cx.with_clip(bounds, |cx| {
            for i in range {
                if self.far && i != self.outermost(self.shown) {
                    continue;
                }
                let action = &self.actions[i];
                let rect = self.action_rect(bounds, i, self.shown);
                let (fill, ink) = if action.danger {
                    (c.danger, sagui_core::style::Theme::foreground_on(c.danger))
                } else if (i - usize::from(i >= self.split) * self.split).is_multiple_of(2) {
                    (c.accent, c.on_accent)
                } else {
                    (c.track, c.text)
                };
                cx.fill_rect(rect, fill);
                if self.pressed == Some(i) {
                    cx.fill_rect(rect, c.pressed.with_alpha(60));
                }
                let style = theme.typography.label;
                let icon = f64::from(theme.metrics.icon_size);
                let mut middle = rect.center().y;
                if let Some(picture) = &action.icon
                    && bounds.height() >= icon + f64::from(style.line_height) + 8.0
                {
                    let at = rect.center() - Vec2::new(0.0, f64::from(style.line_height) * 0.5);
                    picture.paint(cx, Rect::from_center_size(at, (icon, icon)), ink);
                    middle += icon * 0.5 + 2.0;
                }
                cx.with_clip(rect, |cx| {
                    let x = rect.center().x - self.widths[i] * 0.5;
                    chrome::text(cx, self.titles[i].clone(), x, middle, style, ink);
                });
            }
        });
    }

    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, bounds: Rect, _: NodeFlags) -> Propagation {
        match *event {
            Event::PointerPan {
                delta_x, delta_y, ..
            } if self.held || delta_x != 0.0 && !cx.is_fling() => {
                if !self.held {
                    // Nothing there on the side it would uncover.
                    if self.offset == 0.0 && self.room(delta_x) == 0.0 {
                        return Propagation::Continue;
                    }
                    // A finger that set out up or down scrolls, however it goes on.
                    if !cx.is_pan_start() || delta_x.abs() <= delta_y.abs() {
                        return Propagation::Continue;
                    }
                    self.held = true;
                    self.place.set(Place::now(cx));
                    cx.capture_pan();
                }
                let next = self.offset + delta_x;
                // Past what there is on this side, it stays closed.
                self.offset = if self.room(next) == 0.0 {
                    0.0
                } else {
                    next.clamp(-bounds.width(), bounds.width())
                };
                let far =
                    self.offset.abs() > (bounds.width() * 0.6).max(self.room(self.offset) + 24.0);
                if far != self.far {
                    self.far = far;
                    cx.haptic(Haptic::Tick);
                }
                cx.request_layout();
                Propagation::Stop
            }
            Event::PanEnd { velocity_x, .. } if self.held => {
                self.held = false;
                if self.far {
                    cx.haptic(Haptic::Confirm);
                    let i = self.outermost(self.offset);
                    self.run(cx, i);
                    return Propagation::Stop;
                }
                let room = self.room(self.offset);
                let thrown = velocity_x * self.offset.signum();
                let open = thrown > 300.0 || thrown > -300.0 && self.offset.abs() > room * 0.5;
                let to = if open {
                    room * self.offset.signum()
                } else {
                    0.0
                };
                self.go(cx, to);
                Propagation::Stop
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Right,
                ..
            } => {
                self.open_menu(cx, pos);
                Propagation::Stop
            }
            Event::KeyDown { key, modifiers }
                if key == Key::ContextMenu && modifiers.is_empty()
                    || key == Key::F(10) && modifiers == Modifiers::SHIFT =>
            {
                let below = Vec2::new(bounds.width() * 0.5, bounds.height());
                self.open_menu(cx, bounds.origin() + below);
                Propagation::Stop
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if self.offset != 0.0 => {
                self.pressed = self
                    .uncovered()
                    .find(|&i| self.action_rect(bounds, i, self.shown).contains(pos));
                cx.request_paint();
                Propagation::Stop
            }
            Event::PointerUp { pos, .. } if self.offset != 0.0 => {
                let pressed = self.pressed.take();
                match pressed {
                    Some(i) if self.action_rect(bounds, i, self.shown).contains(pos) => {
                        self.run(cx, i);
                    }
                    _ => self.go(cx, 0.0),
                }
                Propagation::Stop
            }
            Event::PointerCancel => {
                self.pressed = None;
                if std::mem::take(&mut self.held) {
                    self.far = false;
                    self.go(cx, 0.0);
                }
                cx.request_paint();
                Propagation::Continue
            }
            _ => Propagation::Continue,
        }
    }

    // There also while they are covered: a screen reader does not swipe rows.
    #[cfg(feature = "a11y")]
    fn semantic_children(&self, bounds: Rect) -> Vec<sagui_core::tree::SemanticChild> {
        use sagui_core::accesskit::{Action, Node, Role};
        let split = self.split;
        (0..self.actions.len())
            .map(|i| {
                let mut node = Node::new(Role::Button);
                node.set_label(self.titles[i].clone());
                node.add_action(Action::Click);
                let side = if i < split { self.cell } else { -self.cell };
                let rect = self.action_rect(bounds, i, side);
                sagui_core::tree::SemanticChild::new(i.to_string(), rect, node)
            })
            .collect()
    }

    #[cfg(feature = "a11y")]
    fn on_child_action(
        &mut self,
        cx: &mut Cx<'_>,
        key: &str,
        action: sagui_core::accesskit::Action,
    ) {
        if action == sagui_core::accesskit::Action::Click
            && let Ok(i) = key.parse::<usize>()
            && i < self.actions.len()
        {
            self.run(cx, i);
        }
    }
}
