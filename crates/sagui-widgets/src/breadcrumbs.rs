//! The path to the current place, each step a way back: [`breadcrumbs`].

use crate::chrome;
use crate::label::{IntoTextSource, TextSource};
use crate::menu::{IntoItemIcon, ItemIcon, MenuItem, popup_menu};
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::{Localization, Message};
use sagui_core::reactive::{self, FxHashSet, IntoReactive, ReactiveProp};
use sagui_core::render::PaintCx;
use sagui_core::style::Theme;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;
use std::cell::RefCell;
use std::rc::Rc;

/// Names the button that stands for the steps left out, among the semantic children.
#[cfg(feature = "a11y")]
const MORE_KEY: &str = "more";

type Press = Rc<RefCell<dyn FnMut()>>;

/// One step of [`breadcrumbs`], made with [`crumb`].
#[derive(Clone)]
pub struct Crumb {
    label: TextSource,
    icon: Option<ItemIcon>,
    press: Option<Press>,
    enabled: ReactiveProp<bool>,
}

/// A step named `label`.
pub fn crumb(label: impl IntoTextSource) -> Crumb {
    Crumb {
        label: label.into_text_source(),
        icon: None,
        press: None,
        enabled: true.into_reactive(),
    }
}

impl Crumb {
    /// What going to this step does. The last step is where the user already is, and
    /// is never pressed.
    #[inline(never)]
    pub fn on_click(mut self, f: impl FnMut() + 'static) -> Self {
        self.press = Some(Rc::new(RefCell::new(f)));
        self
    }

    /// A step that is off is shown dimmed and cannot be pressed.
    #[inline(never)]
    pub fn enabled(mut self, enabled: impl IntoReactive<bool>) -> Self {
        self.enabled = enabled.into_reactive();
        self
    }

    /// A picture before the name: a vector icon, or a short text.
    #[inline(never)]
    pub fn icon(mut self, icon: impl IntoItemIcon) -> Self {
        self.icon = Some(icon.into_item_icon());
        self
    }
}

/// The view made by [`breadcrumbs`].
pub struct Breadcrumbs {
    modifiers: sagui_core::tree::Modifiers,
    crumbs: ReactiveProp<Vec<Crumb>>,
}

/// The path to the current place, from the start to where the user is. When it does
/// not fit, the steps in the middle move into a menu.
///
/// Left and Right move between the steps and Enter goes to one.
///
/// ```ignore
/// breadcrumbs(vec![
///     crumb("Sites").on_click(move || page.set(Page::Sites)),
///     crumb("North").on_click(move || page.set(Page::North)),
///     crumb("Meter 12"),
/// ])
/// ```
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn breadcrumbs(crumbs: impl IntoReactive<Vec<Crumb>>) -> Breadcrumbs {
    Breadcrumbs {
        modifiers: Default::default(),
        crumbs: crumbs.into_reactive(),
    }
}

impl Breadcrumbs {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}

impl View for Breadcrumbs {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = tree.insert_widget(
            Trail {
                source: self.crumbs,
                crumbs: Vec::new(),
                labels: Vec::new(),
                enabled: Vec::new(),
                shown: Vec::new(),
                hidden: 0..0,
                cut: Vec::new(),
                unfit: 0.0,
                look: Look::default(),
                active: usize::MAX,
                hovered: None,
                more_name: String::new(),
            },
            SmallVec::new(),
        );
        modifiers.apply(tree, id)
    }
}

/// What one visible piece of the trail stands for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Step(usize),
    More,
}

#[derive(Clone, Copy, Default)]
struct Look {
    height: f64,
    pad: f64,
    gap: f64,
    icon: f64,
    /// Width of the chevron between two steps.
    between: f64,
}

impl Look {
    fn new(theme: &Theme) -> Self {
        let m = theme.metrics;
        Self {
            height: f64::from(m.control_height),
            pad: f64::from(m.gap_label) * 1.5,
            gap: f64::from(theme.check.gap),
            icon: f64::from(m.icon_size),
            between: f64::from(m.icon_size),
        }
    }
}

struct Trail {
    source: ReactiveProp<Vec<Crumb>>,
    crumbs: Vec<Crumb>,
    labels: Vec<String>,
    enabled: Vec<bool>,
    shown: Vec<(Part, Rect)>,
    /// The steps standing behind the "…".
    hidden: std::ops::Range<usize>,
    /// The names cut short, as drawn.
    cut: Vec<(usize, String)>,
    /// How much narrower the trail is than it can be.
    unfit: f64,
    look: Look,
    /// Which pressable piece the arrow keys are on.
    active: usize,
    hovered: Option<usize>,
    more_name: String,
}

impl Trail {
    fn width(&self, cx: &TreeLayoutCx<'_>, i: usize) -> f64 {
        let mut width = self.look.pad * 2.0
            + chrome::measure(cx, &self.labels[i], cx.theme().typography.body).width;
        if self.crumbs[i].icon.is_some() {
            width += self.look.icon + self.look.gap;
        }
        width.ceil()
    }

    fn more_width(&self) -> f64 {
        self.look.icon + self.look.pad * 2.0
    }

    fn pressable(&self, part: Part) -> bool {
        match part {
            Part::More => true,
            Part::Step(i) => {
                i + 1 < self.crumbs.len() && self.crumbs[i].press.is_some() && self.enabled[i]
            }
        }
    }

    /// Positions in `shown` of the pieces that can be pressed.
    fn stops(&self) -> impl DoubleEndedIterator<Item = usize> + '_ {
        (0..self.shown.len()).filter(|&i| self.pressable(self.shown[i].0))
    }

    fn part_at(&self, pos: Point) -> Option<usize> {
        self.stops().find(|&i| self.shown[i].1.contains(pos))
    }

    fn press(&mut self, cx: &mut Cx<'_>, part: Part, anchor: Rect) {
        match part {
            Part::Step(i) => {
                if let Some(press) = &self.crumbs[i].press {
                    (press.borrow_mut())();
                }
            }
            Part::More => {
                let items: Vec<MenuItem> = self
                    .hidden
                    .clone()
                    .map(|i| {
                        let press = self.crumbs[i].press.clone();
                        let enabled = press.is_some() && self.enabled[i];
                        let item = MenuItem::action(self.labels[i].clone(), move |_| {
                            if let Some(press) = &press {
                                (press.borrow_mut())();
                            }
                        })
                        .enabled(enabled);
                        match &self.crumbs[i].icon {
                            Some(icon) => item.icon(icon.clone()),
                            None => item,
                        }
                    })
                    .collect();
                cx.popup(popup_menu(items)).anchor(anchor).open();
            }
        }
    }
}

impl Trail {
    /// The name of step `i` as drawn.
    fn name(&self, i: usize) -> String {
        let cut = self.cut.iter().find(|(at, _)| *at == i);
        cut.map_or_else(|| self.labels[i].clone(), |(_, name)| name.clone())
    }

    fn draw(&self, cx: &mut PaintCx<'_>, state: NodeFlags) {
        let theme = *cx.theme();
        let c = theme.colors;
        let look = self.look;
        for (position, &(part, rect)) in self.shown.iter().enumerate() {
            let pressable = self.pressable(part);
            let hovered = self.hovered == Some(position);
            if hovered {
                cx.fill_rounded_rect(chrome::rounded(rect, theme.button.radius), c.hover);
            }
            if pressable && position == self.active && state.contains(NodeFlags::FOCUS_VISIBLE) {
                chrome::focus_ring(cx, rect, theme.button.radius);
            }
            if position > 0 {
                let center = Point::new(rect.x0 - look.between * 0.5, rect.center().y);
                crate::icons::disclosure(cx, center, false, c.muted);
            }
            let last = part == Part::Step(self.crumbs.len().saturating_sub(1));
            let off = matches!(part, Part::Step(i) if !self.enabled[i]);
            let color = match () {
                () if off => c.disabled_text,
                () if last || hovered => c.text,
                () => c.muted,
            };
            let mid = rect.center().y;
            cx.with_clip(rect, |cx| {
                let mut x = rect.x0 + look.pad;
                let Part::Step(i) = part else {
                    let step = look.icon * 0.3;
                    for dot in -1..=1 {
                        let at = Point::new(rect.center().x + f64::from(dot) * step, mid);
                        cx.fill_circle(at, look.icon * 0.08, color);
                    }
                    return;
                };
                if let Some(icon) = &self.crumbs[i].icon {
                    let half = look.icon * 0.5;
                    icon.paint(
                        cx,
                        Rect::new(x, mid - half, x + look.icon, mid + half),
                        color,
                    );
                    x += look.icon + look.gap;
                }
                chrome::text(cx, self.name(i), x, mid, theme.typography.body, color);
            });
        }
    }
}

impl Widget for Trail {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn localization_changed(&mut self, localization: &Localization) {
        self.more_name = localization.message(Message::MoreItems).to_string();
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        let ((crumbs, labels, enabled), deps) = reactive::track_reads(|| {
            let crumbs = self.source.eval();
            let labels: Vec<String> = crumbs.iter().map(|c| c.label.eval()).collect();
            let enabled: Vec<bool> = crumbs.iter().map(|c| c.enabled.eval()).collect();
            (crumbs, labels, enabled)
        });
        // The callbacks may have changed even where the names have not.
        let changed = labels != self.labels || enabled != self.enabled;
        self.enabled = enabled;
        self.crumbs = crumbs;
        self.labels = labels;
        (changed, deps)
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        self.look = Look::new(cx.theme());
        let count = self.crumbs.len();
        let width = (0..count).map(|i| self.width(cx, i)).sum::<f64>()
            + self.look.between * count.saturating_sub(1) as f64;
        constraints.constrain(Size::new(width, self.look.height))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, _: &[NodeId], bounds: Rect) {
        let count = self.crumbs.len();
        let widths: Vec<f64> = (0..count).map(|i| self.width(cx, i)).collect();
        let between = self.look.between;
        let mut total = widths.iter().sum::<f64>() + between * count.saturating_sub(1) as f64;
        // The first and the last always stay.
        let mut end = 1;
        while total > bounds.width() + 0.5 && end + 1 < count {
            total -= widths[end];
            total += if end == 1 {
                self.more_width()
            } else {
                -between
            };
            end += 1;
        }
        self.hidden = 1..end;
        let parts: Vec<Part> = (0..count.min(1))
            .map(Part::Step)
            .chain((end > 1).then_some(Part::More))
            .chain((end.max(1)..count).map(Part::Step))
            .collect();
        // What still does not fit is cut, the longest names first.
        let font = cx.theme().typography.body;
        let dots = chrome::measure(cx, "...", font).width;
        let pad = self.look.pad * 2.0;
        let icon = |i: usize| match self.crumbs[i].icon {
            Some(_) => self.look.icon + self.look.gap,
            None => 0.0,
        };
        let (natural, floor): (Vec<f64>, Vec<f64>) = parts
            .iter()
            .map(|part| match *part {
                Part::Step(i) => (widths[i], (pad + icon(i) + dots).ceil()),
                Part::More => (self.more_width(), self.more_width()),
            })
            .unzip();
        let room = bounds.width() - between * parts.len().saturating_sub(1) as f64;
        let (shared, unfit) = if natural.iter().sum::<f64>() > room + 0.5 {
            crate::fit::share(&natural, &floor, room)
        } else {
            (natural.clone(), 0.0)
        };
        self.unfit = unfit;
        self.cut.clear();
        self.shown.clear();
        let mut x = bounds.x0;
        for ((part, width), natural) in parts.into_iter().zip(shared).zip(natural) {
            if let Part::Step(i) = part
                && width + 0.5 < natural
            {
                let name = crate::rich_text::trim_line(
                    &self.labels[i],
                    width - pad - icon(i),
                    crate::rich_text::TextTrimming::CharacterEllipsis,
                    &|s| chrome::measure(cx, s, font).width,
                );
                self.cut.push((i, name));
            }
            let right = (x + width).min(bounds.x1).max(x);
            self.shown
                .push((part, Rect::new(x, bounds.y0, right, bounds.y1)));
            x = right + between;
        }
        if !self.stops().any(|i| i == self.active) {
            let parent = self.stops().next_back();
            self.active = parent.unwrap_or(0);
        }
    }

    fn unfit_width(&self) -> f64 {
        self.unfit
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        if self.unfit > 0.5 {
            cx.with_clip(bounds, |cx| self.draw(cx, state));
        } else {
            self.draw(cx, state);
        }
    }
    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, _: Rect, state: NodeFlags) -> Propagation {
        match *event {
            Event::PointerMove { pos, .. } => {
                let next = self.part_at(pos);
                if next != self.hovered {
                    self.hovered = next;
                    cx.request_paint();
                }
                Propagation::Continue
            }
            Event::PointerLeave => {
                self.hovered = None;
                cx.request_paint();
                Propagation::Continue
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => match self.part_at(pos) {
                Some(i) => {
                    self.active = i;
                    let (part, rect) = self.shown[i];
                    self.press(cx, part, rect);
                    Propagation::Stop
                }
                None => Propagation::Continue,
            },
            Event::KeyDown { key, .. } if state.contains(NodeFlags::FOCUSED) => match key {
                Key::Left | Key::Right => {
                    let next = if key == Key::Left {
                        self.stops().rfind(|&i| i < self.active)
                    } else {
                        self.stops().find(|&i| i > self.active)
                    };
                    if let Some(next) = next {
                        self.active = next;
                        cx.request_paint();
                    }
                    Propagation::Stop
                }
                Key::Enter | Key::Space => match self.shown.get(self.active) {
                    Some(&(part, rect)) if self.pressable(part) => {
                        self.press(cx, part, rect);
                        Propagation::Stop
                    }
                    _ => Propagation::Continue,
                },
                _ => Propagation::Continue,
            },
            _ => Propagation::Continue,
        }
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        Some(sagui_core::accesskit::Node::new(
            sagui_core::accesskit::Role::Navigation,
        ))
    }

    #[cfg(feature = "a11y")]
    fn semantic_children(&self, _: Rect) -> Vec<sagui_core::tree::SemanticChild> {
        use sagui_core::accesskit::{Action, Node, Role};
        self.shown
            .iter()
            .enumerate()
            .map(|(position, &(part, rect))| {
                let (key, mut node) = match part {
                    Part::More => {
                        let mut node = Node::new(Role::Button);
                        node.set_label(self.more_name.clone());
                        (MORE_KEY.to_string(), node)
                    }
                    Part::Step(i) => {
                        let mut node = Node::new(Role::Link);
                        node.set_label(self.labels[i].clone());
                        if i + 1 == self.crumbs.len() {
                            node.set_aria_current(sagui_core::accesskit::AriaCurrent::Page);
                        }
                        if !self.enabled[i] {
                            node.set_disabled();
                        }
                        (i.to_string(), node)
                    }
                };
                if self.pressable(part) {
                    node.add_action(Action::Click);
                }
                let mut child = sagui_core::tree::SemanticChild::new(key, rect, node);
                // Where the focus is, which is not where the user is.
                child.current = position == self.active;
                child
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
        if action != sagui_core::accesskit::Action::Click {
            return;
        }
        let part = if key == MORE_KEY {
            Part::More
        } else {
            match key.parse() {
                Ok(i) => Part::Step(i),
                Err(_) => return,
            }
        };
        if let Some(&(part, rect)) = self.shown.iter().find(|(p, _)| *p == part)
            && self.pressable(part)
        {
            self.press(cx, part, rect);
        }
    }
}
