//! Names on the left and their values on the right: [`details`].

use crate::icon_press::IconPress;
use crate::label::{IntoTextSource, TextSource};
use crate::rich_text::{TextTrimming, TextWrapping, broken, text_block, wrap_lines};
use crate::text_area::Area;
use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::event::{Event, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::{NodeId, SignalId};
use sagui_core::localization::Message;
use sagui_core::reactive::{self, Binding, RwSignal, signal};
use sagui_core::render::PaintCx;
use sagui_core::style::{FontFamily, FontSpec, FontWeight, Theme};
use sagui_core::tree::{Cx, Modifiers, NodeFlags, TreeLayoutCx, UiTree, View, ViewExt, Widget};
use smallvec::{SmallVec, smallvec};

type Build = Box<dyn FnOnce(&mut UiTree) -> NodeId>;
/// Builds the copy button. A pointer, so that only an application that asks for
/// one carries it.
type MountCopy = fn(&mut UiTree, TextSource, TextSource, RwSignal<bool>) -> NodeId;

/// Builds a value that is cut to one line. A pointer, for the same reason.
type MountCut = fn(&mut UiTree, TextSource, bool, TextTrimming) -> NodeId;

enum Value {
    Text(TextSource),
    View(Build),
}

/// One name and its value in [`details`], made by [`detail`] or [`detail_view`].
pub struct Detail {
    name: TextSource,
    value: Value,
    mono: bool,
    copy: Option<(Option<TextSource>, MountCopy)>,
    cut: Option<(TextTrimming, MountCut)>,
}

/// A name and a view, made by [`detail_view`]. It has no text of its own, so it
/// can copy only what [`copy_text`](Self::copy_text) gives it:
///
/// ```compile_fail
/// use sagui_widgets::{detail_view, label};
/// detail_view("State", label("Online")).copyable();
/// ```
pub struct DetailView(Detail);

/// A name and a text. The text can be selected with the pointer, and a closure
/// keeps it up to date.
///
/// ```ignore
/// detail("Serial number", serial).monospace().copyable()
/// ```
pub fn detail(name: impl IntoTextSource, value: impl IntoTextSource) -> Detail {
    Detail {
        name: name.into_text_source(),
        value: Value::Text(value.into_text_source()),
        mono: false,
        copy: None,
        cut: None,
    }
}

/// A name and any view as its value, such as a badge or a link. Screen readers
/// read it in a group with the name.
///
/// ```ignore
/// detail_view("State", badge("Online").success())
/// ```
pub fn detail_view(name: impl IntoTextSource, value: impl View + 'static) -> DetailView {
    DetailView(Detail {
        name: name.into_text_source(),
        value: Value::View(Box::new(move |tree| value.build(tree))),
        mono: false,
        copy: None,
        cut: None,
    })
}

impl DetailView {
    /// Adds a button that copies `text`, as [`Detail::copy_text`] does.
    ///
    /// ```ignore
    /// detail_view("State", badge("Online")).copy_text("Online")
    /// ```
    #[inline(never)]
    pub fn copy_text(self, text: impl IntoTextSource) -> Self {
        Self(self.0.copy_text(text))
    }
}

impl From<DetailView> for Detail {
    fn from(view: DetailView) -> Self {
        view.0
    }
}

impl Detail {
    /// Puts a text value in the fixed-width font.
    #[inline(never)]
    pub fn monospace(mut self) -> Self {
        self.mono = true;
        self
    }

    /// Keeps the value on one line, cut as `trimming` says where it does not
    /// fit, with the whole text in a tooltip then. A click on it marks and
    /// copies the whole text, and so does Ctrl+C after Tab has reached it.
    /// [`TextTrimming::None`] leaves the value wrapping.
    ///
    /// ```ignore
    /// detail("Key", key).monospace().trimming(TextTrimming::MiddleEllipsis)
    /// ```
    #[inline(never)]
    pub fn trimming(mut self, trimming: TextTrimming) -> Self {
        self.cut = (trimming != TextTrimming::None).then_some((trimming, mount_cut as MountCut));
        self
    }

    /// Adds a button that copies the text of the value. It shows while the
    /// pointer is over the row and is always a Tab stop.
    #[inline(never)]
    pub fn copyable(mut self) -> Self {
        let text = self.copy.take().and_then(|(text, _)| text);
        self.copy = Some((text, mount_copy));
        self
    }

    /// Like [`copyable`](Self::copyable), copying `text` instead of what is
    /// shown, such as the whole number behind a rounded one.
    #[inline(never)]
    pub fn copy_text(mut self, text: impl IntoTextSource) -> Self {
        self.copy = Some((Some(text.into_text_source()), mount_copy));
        self
    }
}

fn mount_copy(
    tree: &mut UiTree,
    text: TextSource,
    name: TextSource,
    hovered: RwSignal<bool>,
) -> NodeId {
    let button = IconPress::new(Message::Copy, copy_mark, move |cx: &mut Cx<'_>| {
        cx.clipboard_set(&reactive::untracked(|| text.eval()));
    })
    .then_say(Message::Copied)
    .of(name)
    .revealed_by(hovered);
    tree.insert_widget(button, SmallVec::new())
}

fn mount_cut(tree: &mut UiTree, text: TextSource, mono: bool, trimming: TextTrimming) -> NodeId {
    let mut block = text_block(text)
        .trimming(trimming)
        .tooltip_when_cut()
        .selectable(true);
    if mono {
        block = block.monospace();
    }
    block.build(tree)
}

/// Two sheets, one over the other.
fn copy_mark(cx: &mut PaintCx<'_>, center: Point, size: f64, color: Color) {
    let unit = size / 16.0;
    let sheet = |x: f64, y: f64| {
        let origin = Point::new(center.x + x * unit, center.y + y * unit);
        Rect::from_origin_size(origin, Size::new(8.0 * unit, 9.0 * unit))
    };
    cx.stroke_rounded_rect(
        crate::chrome::rounded(sheet(-2.5, -2.5), (1.5 * unit) as f32),
        color,
        1.3 * unit,
    );
    let back = sheet(-5.5, -6.5);
    let line = |cx: &mut PaintCx<'_>, a: Point, b: Point| cx.draw_line(a, b, color, 1.3 * unit);
    line(
        cx,
        Point::new(back.x0, back.y0),
        Point::new(back.x1, back.y0),
    );
    line(
        cx,
        Point::new(back.x0, back.y0),
        Point::new(back.x0, back.y1),
    );
}

enum Entry {
    Section(TextSource),
    Row(Box<Detail>),
}

/// The view made by [`details`].
pub struct Details {
    modifiers: sagui_core::tree::Modifiers,
    entries: Vec<Entry>,
    name_width: Option<f64>,
    stack_below: Option<f64>,
    lines: bool,
}

/// A table of names and values. The names share one width, that of the longest
/// up to a limit; where there is little room each name goes over its value.
///
/// ```ignore
/// details()
///     .item(detail("Serial number", "HX-10421").copyable())
///     .item(detail_view("State", badge("Online").success()))
///     .section("Network")
///     .item(detail("Address", move || address.get()).monospace())
///     .lines()
/// ```
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn details() -> Details {
    Details {
        modifiers: Default::default(),
        entries: Vec::new(),
        name_width: None,
        stack_below: None,
        lines: false,
    }
}

impl Details {
    /// Adds a row.
    #[inline(never)]
    pub fn item(mut self, item: impl Into<Detail>) -> Self {
        self.entries.push(Entry::Row(Box::new(item.into())));
        self
    }

    /// Adds many rows.
    #[inline(never)]
    pub fn items(mut self, items: impl IntoIterator<Item = impl Into<Detail>>) -> Self {
        for item in items {
            self = self.item(item);
        }
        self
    }

    /// A title over the rows that follow.
    #[inline(never)]
    pub fn section(mut self, title: impl IntoTextSource) -> Self {
        self.entries.push(Entry::Section(title.into_text_source()));
        self
    }

    /// The widest the column of names may be, in DIPs. A longer name wraps.
    #[inline(never)]
    pub fn name_width(mut self, max: f64) -> Self {
        self.name_width = Some(max.max(0.0));
        self
    }

    /// Below this width, in DIPs, names go over their values. 0 keeps them
    /// beside.
    #[inline(never)]
    pub fn stack_below(mut self, width: f64) -> Self {
        self.stack_below = Some(width.max(0.0));
        self
    }

    /// Draws a line between rows.
    #[inline(never)]
    pub fn lines(mut self) -> Self {
        self.lines = true;
        self
    }

    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}

fn named(tree: &mut UiTree, node: NodeId, name: TextSource) {
    let mut modifiers = Modifiers::default();
    modifiers.push(ViewExt::accessible_label((), name));
    modifiers.apply(tree, node);
}

/// A text value: a read-only box without a frame, for its selection, copying by
/// keyboard and the context menu.
fn text_value(tree: &mut UiTree, text: TextSource, mono: bool) -> NodeId {
    let binding = Binding::new(move || text.eval(), |_| {});
    let mut area = Area::new(binding, f64::MAX, 0.0);
    area.rows = Some((1, usize::MAX));
    area.shown = true;
    area.mono = mono;
    area.bare = true;
    area.restyle = crate::textbox::restyle(|style, _, _| crate::textbox::InputStyle {
        background: Color::TRANSPARENT,
        border: Color::TRANSPARENT,
        ..style
    });
    area.build(tree, Default::default(), None)
}

/// How a value is shown, which decides where it stands in its row.
#[derive(Clone, Copy)]
enum Kind {
    /// A text box, as tall as its lines.
    Boxed {
        mono: bool,
    },
    /// One line cut to fit.
    Cut {
        mono: bool,
    },
    View,
}

enum Part {
    Title {
        node: usize,
    },
    Row {
        name: TextSource,
        shown: String,
        lines: Vec<String>,
        value: usize,
        kind: Kind,
        copy: Option<(usize, RwSignal<bool>)>,
    },
}

/// Where a part was put, from the top of the view.
#[derive(Clone, Copy, Default)]
struct Placed {
    top: f64,
    height: f64,
    name_height: f64,
    value: Size,
    /// From the top of the row to the top of the first line of the name, and
    /// how far down a value is moved to share its baseline.
    name_top: f64,
    drop: f64,
}

impl View for Details {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let mut children: SmallVec<[NodeId; 8]> = SmallVec::new();
        let mut parts = Vec::with_capacity(self.entries.len());
        for entry in self.entries {
            match entry {
                Entry::Section(title) => {
                    parts.push(Part::Title {
                        node: children.len(),
                    });
                    let widget = Title {
                        source: title,
                        shown: String::new(),
                    };
                    children.push(tree.insert_widget(widget, SmallVec::new()));
                }
                Entry::Row(row) => {
                    let Detail {
                        name,
                        value,
                        mono,
                        copy,
                        cut,
                    } = *row;
                    let index = children.len();
                    let mut copied = None;
                    let kind = match value {
                        Value::Text(text) => {
                            copied = Some(text.clone());
                            let (node, kind) = match cut {
                                Some((trimming, mount)) => {
                                    (mount(tree, text, mono, trimming), Kind::Cut { mono })
                                }
                                None => (text_value(tree, text, mono), Kind::Boxed { mono }),
                            };
                            named(tree, node, name.clone());
                            children.push(node);
                            kind
                        }
                        Value::View(view) => {
                            let node = view(tree);
                            let group = tree.insert_widget(Group::default(), smallvec![node]);
                            named(tree, group, name.clone());
                            children.push(group);
                            Kind::View
                        }
                    };
                    let copy = copy.and_then(|(other, mount)| {
                        let source = other.or(copied)?;
                        let hovered = signal(false);
                        let at = children.len();
                        children.push(mount(tree, source, name.clone(), hovered));
                        Some((at, hovered))
                    });
                    parts.push(Part::Row {
                        name,
                        shown: String::new(),
                        lines: Vec::new(),
                        value: index,
                        kind,
                        copy,
                    });
                }
            }
        }
        let placed = vec![Placed::default(); parts.len()];
        let id = tree.insert_widget(
            Table {
                parts,
                placed,
                name_limit: self.name_width,
                stack_below: self.stack_below,
                separators: self.lines,
                stacked: false,
                names: 0.0,
            },
            children,
        );
        modifiers.apply(tree, id)
    }
}

/// The group a view value is read in, under the name.
#[derive(Default)]
struct Group {
    size: Size,
}

impl Widget for Group {
    fn debug_name(&self) -> &'static str {
        "detail_value"
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        self.size = cx.measure_child(children[0], BoxConstraints::loose(constraints.max));
        constraints.constrain(self.size)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let size = Size::new(
            self.size.width.min(bounds.width()),
            self.size.height.min(bounds.height()),
        );
        cx.arrange_child(children[0], Rect::from_origin_size(bounds.origin(), size));
    }

    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        Some(sagui_core::accesskit::Node::new(
            sagui_core::accesskit::Role::Group,
        ))
    }
}

/// The title of a section.
struct Title {
    source: TextSource,
    shown: String,
}

impl Widget for Title {
    fn debug_name(&self) -> &'static str {
        "details_section"
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let next = self.source.eval();
            let changed = next != self.shown;
            self.shown = next;
            changed
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        _: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let style = cx.theme().typography.label;
        let width = crate::chrome::measure(cx, &self.shown, style).width;
        constraints.constrain(Size::new(width, f64::from(style.line_height)))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _: NodeFlags) {
        let theme = cx.theme();
        let (style, color) = (theme.typography.label, theme.colors.text);
        let shown = self.shown.clone();
        crate::chrome::text(cx, shown, bounds.x0, bounds.center().y, style, color);
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        let mut node = sagui_core::accesskit::Node::new(sagui_core::accesskit::Role::Heading);
        node.set_label(self.shown.clone());
        Some(node)
    }
}

struct Table {
    parts: Vec<Part>,
    placed: Vec<Placed>,
    name_limit: Option<f64>,
    stack_below: Option<f64>,
    separators: bool,
    stacked: bool,
    /// Width of the column of names.
    names: f64,
}

/// Gap between the columns and between rows.
fn gaps(theme: &Theme) -> (f64, f64) {
    (
        f64::from(theme.metrics.gap_field) * 1.5,
        f64::from(theme.metrics.gap_label),
    )
}

impl Widget for Table {
    fn debug_name(&self) -> &'static str {
        "details"
    }

    fn prefers_fill_width(&self) -> bool {
        true
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let mut changed = false;
            for part in &mut self.parts {
                if let Part::Row { name, shown, .. } = part {
                    let next = name.eval();
                    changed |= next != *shown;
                    *shown = next;
                }
            }
            changed
        })
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        let theme = *cx.theme();
        let (column, between) = gaps(&theme);
        let body = theme.typography.body;
        let input = f64::from(theme.input.height);
        let button = f64::from(theme.metrics.control_height);
        let line = f64::from(body.line_height);
        let size = f64::from(body.size);
        let width = if constraints.max.width.is_finite() {
            constraints.max.width
        } else {
            size * 36.0
        };
        self.stacked = width < self.stack_below.unwrap_or(size * 26.0);
        let longest = self
            .parts
            .iter()
            .filter_map(|part| match part {
                Part::Row { shown, .. } => Some(crate::chrome::measure(cx, shown, body).width),
                Part::Title { .. } => None,
            })
            .fold(0.0, f64::max);
        let limit = self.name_limit.unwrap_or(size * 14.0);
        self.names = longest.min(limit).min(width * 0.5).ceil();
        let names = if self.stacked { width } else { self.names };
        let measure = |s: &str| crate::chrome::measure(cx, s, body).width;
        for part in &mut self.parts {
            if let Part::Row { shown, lines, .. } = part {
                *lines = wrap_lines(shown, names, TextWrapping::Wrap, &measure, Some(broken));
            }
        }
        // Where a line of a face has its baseline in a box as tall as an input,
        // which is where a text box and a centred line put it.
        let baseline = |font: FontSpec| {
            let glyphs = cx.measure_text_styled("Ag", size, &font).height;
            let above = ((input - glyphs) * 0.5).max(0.0);
            cx.text_baseline(size, &font).map(|at| above + at)
        };
        let of_name = crate::chrome::font(body);
        let name_ascent = cx.text_baseline(size, &of_name);
        let of_body = baseline(of_name);
        let of_mono = baseline(FontSpec::new(FontFamily::Monospace, FontWeight::Normal));
        let mut y = 0.0;
        for (index, (part, placed)) in self.parts.iter().zip(&mut self.placed).enumerate() {
            if index > 0 {
                y += between;
                if matches!(part, Part::Title { .. }) {
                    y += column;
                }
            }
            *placed = Placed {
                top: y,
                ..Default::default()
            };
            match part {
                Part::Title { node } => {
                    let loose = BoxConstraints::loose(Size::new(width, f64::INFINITY));
                    placed.value = cx.measure_child(children[*node], loose);
                    placed.height = placed.value.height;
                }
                Part::Row {
                    lines,
                    value,
                    kind,
                    copy,
                    ..
                } => {
                    let beside = if self.stacked {
                        0.0
                    } else {
                        self.names + column
                    };
                    let taken = if copy.is_some() {
                        button + between
                    } else {
                        0.0
                    };
                    let room = (width - beside - taken).max(0.0);
                    let loose = BoxConstraints::loose(Size::new(room, f64::INFINITY));
                    placed.value = cx.measure_child(children[*value], loose);
                    if let Some((at, _)) = copy {
                        let square = BoxConstraints::tight(Size::new(button, button));
                        cx.measure_child(children[*at], square);
                    }
                    placed.name_height = lines.len().max(1) as f64 * line;
                    // How far the value's baseline is above the name's.
                    let value_at = match kind {
                        Kind::Boxed { mono: true } | Kind::Cut { mono: true } => of_mono,
                        _ => of_body,
                    };
                    let rise = match (self.stacked, of_body, value_at) {
                        (false, Some(name), Some(value)) => name - value,
                        _ => 0.0,
                    };
                    placed.drop = rise.max(0.0);
                    placed.name_top = match (of_body, name_ascent) {
                        _ if self.stacked => (line * 0.5) - size * 0.665,
                        (Some(at), Some(ascent)) => at - ascent + (-rise).max(0.0),
                        _ => input * 0.5 - size * 0.665,
                    };
                    // The first line of a name stands where that of a value box does.
                    let name = placed.name_height + (input - line).max(0.0) + (-rise).max(0.0);
                    placed.height = if self.stacked {
                        placed.name_height + placed.value.height.max(input)
                    } else {
                        name.max(placed.value.height + placed.drop).max(input)
                    };
                }
            }
            y += placed.height;
        }
        constraints.constrain(Size::new(width, y))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let theme = *cx.theme();
        let (column, _) = gaps(&theme);
        let input = f64::from(theme.input.height);
        let button = f64::from(theme.metrics.control_height);
        for (part, placed) in self.parts.iter().zip(&self.placed) {
            let top = bounds.y0 + placed.top;
            match part {
                Part::Title { node } => {
                    let origin = Point::new(bounds.x0, top);
                    cx.arrange_child(
                        children[*node],
                        Rect::from_origin_size(origin, placed.value),
                    );
                }
                Part::Row {
                    value, kind, copy, ..
                } => {
                    let (x, y) = if self.stacked {
                        (bounds.x0, top + placed.name_height)
                    } else {
                        (bounds.x0 + self.names + column, top)
                    };
                    let down = ((input - placed.value.height) * 0.5).max(0.0);
                    let origin = match kind {
                        Kind::Boxed { .. } => Point::new(x, y + placed.drop),
                        Kind::Cut { .. } => Point::new(x, y + down + placed.drop),
                        Kind::View => Point::new(x, y + down),
                    };
                    cx.arrange_child(
                        children[*value],
                        Rect::from_origin_size(origin, placed.value),
                    );
                    if let Some((at, _)) = copy {
                        let left = (bounds.x1 - button).max(bounds.x0);
                        let down = y + (input - button) * 0.5;
                        cx.arrange_child(
                            children[*at],
                            Rect::from_origin_size(
                                Point::new(left, down),
                                Size::new(button, button),
                            ),
                        );
                    }
                }
            }
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _: NodeFlags) {
        let theme = *cx.theme();
        let (_, between) = gaps(&theme);
        let body = theme.typography.body;
        let line = f64::from(body.line_height);
        for (index, (part, placed)) in self.parts.iter().zip(&self.placed).enumerate() {
            let Part::Row { lines, .. } = part else {
                continue;
            };
            let top = bounds.y0 + placed.top;
            if self.separators && index > 0 && matches!(self.parts[index - 1], Part::Row { .. }) {
                let y = top - between * 0.5;
                cx.draw_line(
                    Point::new(bounds.x0, y),
                    Point::new(bounds.x1, y),
                    theme.colors.hairline,
                    1.0,
                );
            }
            for (i, text) in lines.iter().enumerate() {
                let at = Point::new(bounds.x0, top + placed.name_top + i as f64 * line);
                let (size, font) = (f64::from(body.size), crate::chrome::font(body));
                cx.draw_text_styled(text.clone(), at, size, font, theme.colors.muted);
            }
        }
    }

    fn event(&mut self, _: &mut Cx<'_>, event: &Event, bounds: Rect, _: NodeFlags) -> Propagation {
        let at = match *event {
            Event::PointerMove { pos, .. } => Some(pos.y - bounds.y0),
            Event::PointerLeave => None,
            _ => return Propagation::Continue,
        };
        for (part, placed) in self.parts.iter().zip(&self.placed) {
            if let Part::Row {
                copy: Some((_, hovered)),
                ..
            } = part
            {
                let over = at.is_some_and(|y| y >= placed.top && y < placed.top + placed.height);
                hovered.set_if_changed(over);
            }
        }
        Propagation::Continue
    }
}
