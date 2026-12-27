//! A list beside the details of what is chosen in it: [`master_detail`].

use crate::icon_press::IconPress;
use crate::label::{IntoTextSource, TextSource};
use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::event::{Event, Key, Modifiers, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::{Localization, Message};
use sagui_core::reactive::{self, Bind, Binding, signal};
use sagui_core::render::PaintCx;
use sagui_core::tree::{CursorType, Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::{SmallVec, smallvec};
use std::cell::Cell;
use std::rc::Rc;

type Build = Box<dyn FnOnce(&mut UiTree) -> NodeId>;

/// Width of the list until the user or the application says otherwise.
const LIST_WIDTH: f64 = 320.0;
/// How far a key press moves the divider.
const STEP: f64 = 16.0;

/// The children, in order.
const LIST: usize = 0;
/// Before the details, so that Tab reaches the way back where it is seen.
const BACK: usize = 1;
const DETAIL: usize = 2;
const EMPTY: usize = 3;
const DIVIDER: usize = 4;

/// The view made by [`master_detail`].
pub struct MasterDetail {
    modifiers: sagui_core::tree::Modifiers,
    chosen: Binding<bool>,
    list: Build,
    detail: Build,
    empty: Option<Build>,
    width: Option<Binding<f64>>,
    min_list: f64,
    min_detail: f64,
    narrow_below: Option<f64>,
    label: Option<TextSource>,
}

/// A list beside the details of what is chosen in it.
///
/// `chosen` says whether something is chosen, and is written with `false` when
/// the user goes back. Over the selection of your list, pass
/// `Binding::new(get, set)`.
/// Both views stay alive, so `detail` has to follow the selection itself.
///
/// Where there is no room for both, one side shows at a time: the list, or the
/// details under an arrow that leads back. Back also is the back button of a
/// mouse, Alt+Left and the Back gesture of a phone.
///
/// ```ignore
/// let device = signal(None::<DeviceId>);
/// master_detail(
///     Binding::new(move || device.get().is_some(), move |_| device.set(None)),
///     device_list(device),
///     device_page(device),
/// )
/// .empty(empty_state("Choose a device"))
/// ```
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn master_detail(
    chosen: impl Bind<bool>,
    list: impl View + 'static,
    detail: impl View + 'static,
) -> MasterDetail {
    MasterDetail {
        modifiers: Default::default(),
        chosen: chosen.bind(),
        list: Box::new(move |tree| list.build(tree)),
        detail: Box::new(move |tree| detail.build(tree)),
        empty: None,
        width: None,
        min_list: 220.0,
        min_detail: 360.0,
        narrow_below: None,
        label: None,
    }
}

impl MasterDetail {
    /// Shown in place of the details while nothing is chosen.
    #[inline(never)]
    pub fn empty(mut self, view: impl View + 'static) -> Self {
        self.empty = Some(Box::new(move |tree| view.build(tree)));
        self
    }

    /// The width of the list in DIPs, to keep it between runs: a signal, or a
    /// `Binding::new(get, set)`. It is written when the user moves the divider. Without
    /// it the width is 320 and lasts as long as the view.
    #[inline(never)]
    pub fn list_width(mut self, width: impl Bind<f64>) -> Self {
        self.width = Some(width.bind());
        self
    }

    /// The narrowest the list gets. Default 220.
    #[inline(never)]
    pub fn min_list(mut self, width: f64) -> Self {
        self.min_list = width.max(0.0);
        self
    }

    /// The narrowest the details get beside the list. Default 360.
    #[inline(never)]
    pub fn min_detail(mut self, width: f64) -> Self {
        self.min_detail = width.max(0.0);
        self
    }

    /// Below this width one side shows at a time. Default: the sum of
    /// [`min_list`](Self::min_list) and [`min_detail`](Self::min_detail).
    #[inline(never)]
    pub fn narrow_below(mut self, width: f64) -> Self {
        self.narrow_below = Some(width.max(0.0));
        self
    }

    /// Names the divider for screen readers.
    #[inline(never)]
    pub fn label(mut self, label: impl IntoTextSource) -> Self {
        self.label = Some(label.into_text_source());
        self
    }

    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}

/// Where the divider may be, as the last layout found it.
#[derive(Clone, Copy, Default)]
struct Room {
    left: f64,
    width: f64,
    min: f64,
    max: f64,
}

impl View for MasterDetail {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let width = self.width.unwrap_or_else(|| signal(LIST_WIDTH).bind());
        let chosen = self.chosen;
        let list = (self.list)(tree);
        let detail = (self.detail)(tree);
        let empty = match self.empty {
            Some(view) => view(tree),
            None => ().build(tree),
        };
        let room = Rc::new(Cell::new(Room::default()));
        let divider = tree.insert_widget(
            Divider {
                width: width.clone(),
                room: room.clone(),
                label: self.label,
                name: String::new(),
                default_name: String::new(),
                grabbed: None,
                hovered: false,
            },
            SmallVec::new(),
        );
        let back_chosen = chosen.clone();
        let back = IconPress::new(Message::Back, back_mark, move |_| back_chosen.set(false));
        let back = tree.insert_widget(back, SmallVec::new());
        let narrow = Rc::new(Cell::new(false));
        let id = tree.insert_widget(
            Both {
                chosen: chosen.clone(),
                is_chosen: chosen.get(),
                was_chosen: chosen.get(),
                width,
                stored: LIST_WIDTH,
                min_list: self.min_list,
                min_detail: self.min_detail,
                narrow_below: self.narrow_below,
                narrow: narrow.clone(),
                room,
                covered: None,
                bar: 0.0,
            },
            smallvec![list, back, detail, empty, divider],
        );
        let active = chosen.clone();
        tree.on_back(
            id,
            move || narrow.get() && active.get(),
            move || chosen.set(false),
        );
        modifiers.apply(tree, id)
    }
}

fn back_mark(cx: &mut PaintCx<'_>, center: Point, size: f64, color: Color) {
    crate::icons::draw_arrow_left(cx, center, size, color);
}

struct Both {
    chosen: Binding<bool>,
    is_chosen: bool,
    /// What the focus was last moved for.
    was_chosen: bool,
    width: Binding<f64>,
    stored: f64,
    min_list: f64,
    min_detail: f64,
    narrow_below: Option<f64>,
    narrow: Rc<Cell<bool>>,
    room: Rc<Cell<Room>>,
    /// What had the focus in the list when the details covered it.
    covered: Option<(NodeId, bool)>,
    /// Height of the bar with the way back.
    bar: f64,
}

impl Both {
    fn shows(&self, index: usize) -> bool {
        let narrow = self.narrow.get();
        match index {
            LIST => !narrow || !self.is_chosen,
            DETAIL => self.is_chosen,
            EMPTY => !narrow && !self.is_chosen,
            DIVIDER => !narrow,
            _ => narrow && self.is_chosen,
        }
    }

    /// The width of the list in `total`.
    fn list_width(&self, total: f64) -> f64 {
        let max = (total - self.min_detail - 1.0).max(self.min_list);
        let stored = if self.stored.is_finite() {
            self.stored
        } else {
            LIST_WIDTH
        };
        stored.clamp(self.min_list, max).min(total)
    }
}

impl Widget for Both {
    fn debug_name(&self) -> &'static str {
        "master_detail"
    }

    fn prefers_fill_width(&self) -> bool {
        true
    }

    fn hit_test_visible(&self) -> bool {
        false
    }

    fn is_child_visible(&self, index: usize) -> bool {
        self.shows(index)
    }

    fn child_clip(&self, bounds: Rect, index: usize) -> Option<sagui_core::tree::ChildClip> {
        let width = self.room.get().width;
        let split = bounds.x0 + width;
        let rect = match index {
            LIST if !self.narrow.get() => Rect::new(bounds.x0, bounds.y0, split, bounds.y1),
            DETAIL | EMPTY if !self.narrow.get() => Rect::new(
                (split + 1.0).min(bounds.x1),
                bounds.y0,
                bounds.x1,
                bounds.y1,
            ),
            _ => bounds,
        };
        Some(sagui_core::tree::ChildClip::rect(rect))
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let chosen = self.chosen.get();
            let stored = self.width.get();
            let changed = chosen != self.is_chosen || stored != self.stored;
            (self.is_chosen, self.stored) = (chosen, stored);
            changed
        })
    }

    fn update_dynamic_children(&mut self, tree: &mut UiTree, self_id: NodeId) -> bool {
        if self.is_chosen == self.was_chosen {
            return false;
        }
        self.was_chosen = self.is_chosen;
        let parts = tree.children_of(self_id);
        let (list, detail, back) = (parts[LIST], parts[DETAIL], parts[BACK]);
        let focus = tree.focus_now();
        let narrow = self.narrow.get();
        if self.is_chosen {
            if narrow && tree.may_move_focus_in(self_id) {
                self.covered = focus;
                if let Some((_, visible)) = focus
                    && !tree.focus_into(detail, visible)
                {
                    tree.focus_into(back, visible);
                }
            }
        } else if let Some((_, visible)) = focus {
            let in_detail = tree.may_move_focus_in(detail) || tree.may_move_focus_in(back);
            if narrow && tree.may_move_focus_in(self_id) {
                if let Some(covered) = self.covered.take() {
                    tree.give_focus_back(covered);
                }
                if tree
                    .focus_now()
                    .is_none_or(|(id, _)| Some(id) == focus.map(|f| f.0))
                {
                    tree.focus_into(list, visible);
                }
            } else if in_detail {
                tree.focus_into(list, visible);
            }
        }
        false
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let max = constraints.max;
        let below = self.narrow_below.unwrap_or(self.min_list + self.min_detail);
        self.narrow.set(max.width < below);
        self.bar = f64::from(cx.theme().bars.page_height);
        let total = if max.width.is_finite() {
            max.width
        } else {
            self.min_list + self.min_detail
        };
        let list = if self.narrow.get() {
            total
        } else {
            self.list_width(total)
        };
        let least = if max.height.is_finite() {
            max.height
        } else {
            0.0
        };
        let aside = f64::from(cx.theme().metrics.gap_label);
        let tight = |width: f64, taken: f64| BoxConstraints {
            min: Size::new(width, (least - taken).max(0.0)),
            max: Size::new(width, (max.height - taken).max(0.0)),
        };
        let mut height = 0.0_f64;
        for (index, &child) in children.iter().enumerate() {
            if !self.shows(index) {
                continue;
            }
            let own = match index {
                LIST if self.narrow.get() => cx.measure_child(child, tight(list, 0.0)),
                LIST => cx.measure_child(child, tight((list - aside).max(0.0), 0.0)),
                DETAIL if self.narrow.get() => {
                    let own = cx.measure_child(child, tight(total, self.bar));
                    Size::new(own.width, own.height + self.bar)
                }
                DETAIL | EMPTY => {
                    cx.measure_child(child, tight((total - list - 1.0).max(0.0), 0.0))
                }
                _ => continue,
            };
            height = height.max(own.height);
        }
        if max.height.is_finite() {
            height = max.height;
        }
        constraints.constrain(Size::new(total, height))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        for (index, &child) in children.iter().enumerate() {
            if !self.shows(index) {
                cx.take_focus_from(child);
            }
        }
        if self.narrow.get() {
            self.room.set(Room {
                left: bounds.x0,
                width: bounds.width(),
                ..Room::default()
            });
            if self.is_chosen {
                let square = Size::new(self.bar, self.bar);
                cx.measure_child(children[BACK], BoxConstraints::tight(square));
                cx.arrange_child(
                    children[BACK],
                    Rect::from_origin_size(bounds.origin(), square),
                );
                let top = (bounds.y0 + self.bar).min(bounds.y1);
                let under = Rect::new(bounds.x0, top, bounds.x1, bounds.y1);
                cx.arrange_child(children[DETAIL], under);
            } else {
                cx.arrange_child(children[LIST], bounds);
            }
            return;
        }
        let total = bounds.width();
        let width = self.list_width(total);
        self.room.set(Room {
            left: bounds.x0,
            width,
            min: self.min_list.min(total),
            max: (total - self.min_detail - 1.0)
                .max(self.min_list)
                .min(total),
        });
        let split = bounds.x0 + width;
        // The list keeps a little off the divider.
        let aside = f64::from(cx.theme().metrics.gap_label);
        cx.arrange_child(
            children[LIST],
            Rect::new(
                bounds.x0,
                bounds.y0,
                (split - aside).max(bounds.x0),
                bounds.y1,
            ),
        );
        let rest = Rect::new(
            (split + 1.0).min(bounds.x1),
            bounds.y0,
            bounds.x1,
            bounds.y1,
        );
        let side = if self.is_chosen { DETAIL } else { EMPTY };
        cx.arrange_child(children[side], rest);
        let grab = f64::from(cx.theme().metrics.control_height) * 0.3;
        let strip = Rect::new(split - grab * 0.5, bounds.y0, split + grab * 0.5, bounds.y1);
        cx.measure_child(children[DIVIDER], BoxConstraints::tight(strip.size()));
        cx.arrange_child(children[DIVIDER], strip);
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _: NodeFlags) {
        let color = cx.theme().colors.hairline;
        if !self.narrow.get() {
            let x = bounds.x0 + self.room.get().width;
            cx.fill_rect(Rect::new(x, bounds.y0, x + 1.0, bounds.y1), color);
        } else if self.is_chosen {
            let y = bounds.y0 + self.bar - 0.5;
            let (from, to) = (Point::new(bounds.x0, y), Point::new(bounds.x1, y));
            cx.draw_line(from, to, color, 1.0);
        }
    }

    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, _: Rect, _: NodeFlags) -> Propagation {
        let back = match *event {
            Event::PointerDown {
                button: MouseButton::Back,
                ..
            } => true,
            Event::KeyDown { key, modifiers } => key == Key::Left && modifiers == Modifiers::ALT,
            _ => false,
        };
        if back && self.narrow.get() && self.chosen.get() {
            self.chosen.set(false);
            cx.request_layout();
            return Propagation::Stop;
        }
        Propagation::Continue
    }
}

/// The strip over the line between the two, which the user drags.
struct Divider {
    width: Binding<f64>,
    room: Rc<Cell<Room>>,
    label: Option<TextSource>,
    name: String,
    default_name: String,
    /// How far from the line a drag took hold.
    grabbed: Option<f64>,
    hovered: bool,
}

impl Divider {
    fn resize(&mut self, cx: &mut Cx<'_>, width: f64) {
        let room = self.room.get();
        self.width
            .set(width.clamp(room.min, room.max.max(room.min)));
        cx.request_layout();
    }
}

impl Widget for Divider {
    fn debug_name(&self) -> &'static str {
        "divider"
    }

    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn keeps_focus_on_press(&self, _: Point, _: Rect) -> bool {
        true
    }

    fn cursor(&self) -> Option<CursorType> {
        Some(CursorType::ResizeEW)
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let name = self
                .label
                .as_ref()
                .map(TextSource::eval)
                .unwrap_or_default();
            let changed = name != self.name;
            self.name = name;
            changed
        })
    }

    fn localization_changed(&mut self, localization: &Localization) {
        localization
            .message(Message::SplitterName)
            .clone_into(&mut self.default_name);
    }

    fn measure(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], c: BoxConstraints) -> Size {
        c.min
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        if self.grabbed.is_some() || self.hovered || state.contains(NodeFlags::FOCUS_VISIBLE) {
            let theme = *cx.theme();
            let width = f64::from(theme.button.focus_width).max(1.0);
            let x = bounds.center().x;
            let line = Rect::new(x - width * 0.5, bounds.y0, x + width * 0.5, bounds.y1);
            cx.fill_rect(line, theme.colors.accent);
        }
    }

    fn claims_touch_drag(&self, _: Point, _: f64, _: f64, _: Rect) -> bool {
        true
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        let room = self.room.get();
        match *event {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.grabbed = Some(pos.x - (room.left + room.width));
            }
            Event::PointerMove { pos, .. } => {
                let entered = !std::mem::replace(&mut self.hovered, bounds.contains(pos));
                match self.grabbed {
                    Some(off) if state.contains(NodeFlags::PRESSED) => {
                        self.resize(cx, pos.x - off - room.left);
                    }
                    _ if entered => cx.request_paint(),
                    _ => return Propagation::Continue,
                }
                return Propagation::Stop;
            }
            Event::PointerUp {
                button: MouseButton::Left,
                ..
            }
            | Event::PointerCancel
                if self.grabbed.is_some() =>
            {
                self.grabbed = None;
            }
            Event::PointerLeave => {
                self.hovered = false;
                cx.request_paint();
                return Propagation::Continue;
            }
            Event::KeyDown { key, modifiers }
                if modifiers.is_empty() && state.contains(NodeFlags::FOCUSED) =>
            {
                match key {
                    Key::Left => self.resize(cx, room.width - STEP),
                    Key::Right => self.resize(cx, room.width + STEP),
                    _ => return Propagation::Continue,
                }
            }
            _ => return Propagation::Continue,
        }
        cx.request_paint();
        Propagation::Stop
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        use sagui_core::accesskit::{Action, Node, Orientation, Role};
        let room = self.room.get();
        let mut node = Node::new(Role::Splitter);
        node.set_label(if self.name.is_empty() {
            self.default_name.clone()
        } else {
            self.name.clone()
        });
        node.set_orientation(Orientation::Vertical);
        node.set_numeric_value(room.width.round());
        node.set_min_numeric_value(room.min.round());
        node.set_max_numeric_value(room.max.round());
        node.add_action(Action::Focus);
        node.add_action(Action::Increment);
        node.add_action(Action::Decrement);
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        cx: &mut Cx<'_>,
        request: &sagui_core::accesskit::ActionRequest,
        _: Rect,
        _: NodeFlags,
    ) {
        use sagui_core::accesskit::Action;
        let step = match request.action {
            Action::Increment => STEP,
            Action::Decrement => -STEP,
            _ => return,
        };
        self.resize(cx, self.room.get().width + step);
    }
}
