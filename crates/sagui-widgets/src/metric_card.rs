//! One number that matters, on a card: [`metric_card`].

use crate::badge::BadgeTone;
use crate::chrome;
use crate::label::{IntoTextSource, TextSource};
use crate::rich_text::{TextTrimming, trim_line};
use rustc_hash::FxHashSet;
use sagui_core::color::Color;
use sagui_core::event::{Event, Key, MouseButton, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::held::BoxFn;
use sagui_core::id::{NodeId, SignalId};
use sagui_core::reactive;
use sagui_core::render::{Icon, PaintCx};
use sagui_core::style::{TextStyle, Theme};
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use smallvec::SmallVec;

type Build = Box<dyn FnOnce(&mut UiTree) -> NodeId>;
type Click = BoxFn<dyn FnMut(&mut Cx<'_>)>;

/// The narrowest and the widest a chart beside the value is.
const BESIDE: (f64, f64) = (72.0, 128.0);

/// The view made by [`metric_card`].
pub struct MetricCard {
    modifiers: sagui_core::tree::Modifiers,
    name: TextSource,
    value: TextSource,
    icon: Option<Icon>,
    lines: Vec<TextSource>,
    tones: Vec<Option<BadgeTone>>,
    chart: Option<Build>,
    beside: bool,
    click: Option<Click>,
}

/// A card with an icon, a name, a large value and lines under it. The value and
/// the lines can be closures, for live numbers. It fills the width it is given.
///
/// ```ignore
/// metric_card("Devices online", move || online.get().to_string())
///     .icon(icons::WIFI)
///     .line(move || format!("of {}", total.get()))
///     .on_click(open_devices)
/// ```
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn metric_card(name: impl IntoTextSource, value: impl IntoTextSource) -> MetricCard {
    MetricCard {
        modifiers: Default::default(),
        name: name.into_text_source(),
        value: value.into_text_source(),
        icon: None,
        lines: Vec::new(),
        tones: Vec::new(),
        chart: None,
        beside: false,
        click: None,
    }
}

impl MetricCard {
    /// A picture before the name. It says nothing to assistive technology.
    #[inline(never)]
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// A muted line under the value. Call it once for each.
    #[inline(never)]
    pub fn line(mut self, text: impl IntoTextSource) -> Self {
        self.lines.push(text.into_text_source());
        self.tones.push(None);
        self
    }

    /// The colour of the line added last, in place of the muted one, for a
    /// number to worry about. The text has to say it too.
    ///
    /// ```
    /// use sagui_widgets::{BadgeTone, metric_card};
    ///
    /// metric_card("Consumers", "12")
    ///     .line("1 at its limit")
    ///     .line_tone(BadgeTone::Warning);
    /// ```
    #[inline(never)]
    pub fn line_tone(mut self, tone: BadgeTone) -> Self {
        if let Some(last) = self.tones.last_mut() {
            *last = Some(tone);
        }
        self
    }

    /// A small chart at the foot of the card, as wide as the card's content.
    /// Give it a height.
    #[inline(never)]
    pub fn chart(mut self, view: impl View + 'static) -> Self {
        self.chart = Some(Box::new(move |tree| view.build(tree)));
        self.beside = false;
        self
    }

    /// Like [`chart`](Self::chart), with the chart at the end side of the value.
    /// A card too narrow for both puts it under the text. A card has one chart.
    ///
    /// ```
    /// use sagui_widgets::{metric_card, progress_bar};
    ///
    /// metric_card("Disk", "71%").chart_beside(progress_bar(0.71).height(8.0));
    /// ```
    #[inline(never)]
    pub fn chart_beside(mut self, view: impl View + 'static) -> Self {
        self = self.chart(view);
        self.beside = true;
        self
    }

    /// Makes the card a button, for the pointer, the keyboard and screen readers.
    #[inline(never)]
    pub fn on_click(self, mut on_click: impl FnMut() + 'static) -> Self {
        self.on_click_with(move |_| on_click())
    }

    /// Like [`on_click`](Self::on_click), with the event context.
    #[inline(never)]
    pub fn on_click_with(mut self, on_click: impl FnMut(&mut Cx<'_>) + 'static) -> Self {
        self.click = Some(BoxFn::new(Box::new(on_click)));
        self
    }

    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}

impl View for MetricCard {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let children: SmallVec<[NodeId; 8]> = self
            .chart
            .take()
            .map(|chart| chart(tree))
            .into_iter()
            .collect();
        let id = tree.insert_widget(
            Card {
                name_source: self.name,
                value_source: self.value,
                line_sources: self.lines,
                tones: self.tones,
                beside: self.beside,
                fits_beside: false,
                icon: self.icon,
                click: self.click,
                name: String::new(),
                value: String::new(),
                lines: Vec::new(),
                shown: Vec::new(),
                chart: Size::ZERO,
                pressed: false,
            },
            children,
        );
        modifiers.apply(tree, id)
    }
}

struct Card {
    name_source: TextSource,
    value_source: TextSource,
    line_sources: Vec<TextSource>,
    tones: Vec<Option<BadgeTone>>,
    beside: bool,
    /// Whether the last layout had room for the chart beside the text.
    fits_beside: bool,
    icon: Option<Icon>,
    click: Option<Click>,
    name: String,
    value: String,
    lines: Vec<String>,
    /// Name, value and lines, cut to the width of the card.
    shown: Vec<String>,
    chart: Size,
    pressed: bool,
}

/// The text with every digit as wide as an eight, so that a number that
/// changes does not change what the card asks for.
fn steady(value: &str) -> String {
    value
        .chars()
        .map(|c| if c.is_ascii_digit() { '8' } else { c })
        .collect()
}

/// The value's size, in digits of one width.
fn value_size(cx: &TreeLayoutCx<'_>, text: &str, style: TextStyle) -> Size {
    let font = chrome::font(style).tabular();
    cx.measure_text_styled(text, f64::from(style.size), &font)
}

fn line_height(style: TextStyle) -> f64 {
    f64::from(style.line_height)
}

/// The icon's side and the room it takes with its gap.
fn lead(theme: &Theme, icon: bool) -> (f64, f64) {
    let side = f64::from(theme.metrics.icon_size);
    let room = if icon {
        side + f64::from(theme.metrics.gap_label)
    } else {
        0.0
    };
    (side, room)
}

impl Card {
    fn text_height(&self, theme: &Theme) -> f64 {
        line_height(theme.typography.label)
            + line_height(theme.typography.title)
            + line_height(theme.typography.caption) * self.lines.len() as f64
    }

    fn line(cx: &mut PaintCx<'_>, text: &str, at: Point, style: TextStyle, color: Color) {
        let middle = at.y + line_height(style) * 0.5;
        chrome::text(cx, text, at.x, middle, style, color);
    }

    fn run(&mut self, cx: &mut Cx<'_>) {
        if let Some(click) = &mut self.click {
            click(cx);
        }
    }

    #[cfg(feature = "a11y")]
    fn spoken(&self) -> String {
        let mut said = format!("{}: {}", self.name, self.value);
        for line in &self.lines {
            said.push_str(", ");
            said.push_str(line);
        }
        said
    }
}

impl Widget for Card {
    fn debug_name(&self) -> &'static str {
        "metric_card"
    }

    fn initial_flags(&self) -> NodeFlags {
        if self.click.is_some() {
            NodeFlags::FOCUSABLE
        } else {
            NodeFlags::empty()
        }
    }

    fn prefers_fill_width(&self) -> bool {
        true
    }

    fn semantic_leaf(&self) -> bool {
        self.click.is_some()
    }

    fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
        reactive::track_reads(|| {
            let name = self.name_source.eval();
            let value = self.value_source.eval();
            let lines: Vec<String> = self.line_sources.iter().map(TextSource::eval).collect();
            let changed = name != self.name || value != self.value || lines != self.lines;
            (self.name, self.value, self.lines) = (name, value, lines);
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
        let pad = f64::from(theme.container.padding);
        let t = theme.typography;
        let lead = lead(&theme, self.icon.is_some()).1;
        let mut widest = lead + chrome::measure(cx, &self.name, t.label).width;
        widest = widest.max(value_size(cx, &steady(&self.value), t.title).width);
        for line in &self.lines {
            widest = widest.max(chrome::measure(cx, &steady(line), t.caption).width);
        }
        let gap = f64::from(theme.metrics.gap_label) * 2.0;
        let inner = (constraints.max.width - pad * 2.0).max(0.0);
        let room = inner - widest - gap;
        self.fits_beside = self.beside && room >= BESIDE.0;
        self.chart = match children.first() {
            Some(&chart) => cx.measure_child(
                chart,
                BoxConstraints::loose(Size::new(
                    if self.fits_beside {
                        room.min(BESIDE.1)
                    } else {
                        inner
                    },
                    f64::INFINITY,
                )),
            ),
            None => Size::ZERO,
        };
        let content = if self.fits_beside {
            widest + gap + self.chart.width
        } else {
            widest.max(self.chart.width)
        };
        let width = (content + pad * 2.0)
            .min(constraints.max.width)
            .max(constraints.min.width);
        let mut height = self.text_height(&theme) + pad * 2.0;
        if self.fits_beside {
            height = height.max(self.chart.height + pad * 2.0);
        } else if !children.is_empty() {
            height += self.chart.height + f64::from(theme.metrics.gap_label);
        }
        constraints.constrain(Size::new(width, height))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        let theme = *cx.theme();
        let pad = f64::from(theme.container.padding);
        let width = (bounds.width() - pad * 2.0).max(0.0);
        let t = theme.typography;
        let lead = lead(&theme, self.icon.is_some()).1;
        let beside = if self.fits_beside {
            self.chart.width + f64::from(theme.metrics.gap_label) * 2.0
        } else {
            0.0
        };
        let text_width = (width - beside).max(0.0);
        let trim = |text: &str, width: f64, style: TextStyle| {
            trim_line(text, width, TextTrimming::CharacterEllipsis, &|s| {
                chrome::measure(cx, s, style).width
            })
        };
        self.shown = [
            trim(&self.name, text_width - lead, t.label),
            trim_line(
                &self.value,
                text_width,
                TextTrimming::CharacterEllipsis,
                &|s| value_size(cx, s, t.title).width,
            ),
        ]
        .into_iter()
        .chain(
            self.lines
                .iter()
                .map(|line| trim(line, text_width, t.caption)),
        )
        .collect();
        if let Some(&chart) = children.first() {
            let (at, wide) = if self.fits_beside {
                let free = bounds.height() - self.chart.height;
                let at = Point::new(bounds.x1 - pad - self.chart.width, bounds.y0 + free * 0.5);
                (at, self.chart.width)
            } else {
                let y =
                    bounds.y0 + pad + self.text_height(&theme) + f64::from(theme.metrics.gap_label);
                (Point::new(bounds.x0 + pad, y), width)
            };
            cx.arrange_child(
                chart,
                Rect::from_origin_size(at, Size::new(wide, self.chart.height)),
            );
        }
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let theme = *cx.theme();
        let c = theme.colors;
        let t = theme.typography;
        let shape = chrome::rounded(bounds, theme.container.radius);
        cx.fill_rounded_rect(shape, c.surface);
        if self.click.is_some() && !state.contains(NodeFlags::DISABLED) {
            if self.pressed {
                cx.fill_rounded_rect(shape, c.pressed);
            } else if state.contains(NodeFlags::HOVERED) {
                cx.fill_rounded_rect(shape, c.hover);
            }
        }
        cx.stroke_rounded_rect(shape, c.hairline, 1.0);
        if state.contains(NodeFlags::FOCUS_VISIBLE) {
            chrome::focus_ring(cx, bounds, theme.container.radius);
        }
        let pad = f64::from(theme.container.padding);
        let (ink, muted) = if state.contains(NodeFlags::DISABLED) {
            (c.disabled_text, c.disabled_text)
        } else {
            (c.text, c.muted)
        };
        let x = bounds.x0 + pad;
        let mut y = bounds.y0 + pad;
        cx.with_clip(bounds.inset(-1.0), |cx| {
            let (side, lead) = lead(&theme, self.icon.is_some());
            if let Some(icon) = self.icon {
                let top = y + (line_height(t.label) - side) * 0.5;
                cx.draw_icon(icon, Rect::new(x, top, x + side, top + side), muted);
            }
            let mut shown = self.shown.iter();
            let mut next = || shown.next().map_or("", String::as_str);
            Self::line(cx, next(), Point::new(x + lead, y), t.label, muted);
            y += line_height(t.label);
            let size = f64::from(t.title.size);
            // Where `chrome::text` would put it.
            let top = y + line_height(t.title) * 0.5 - size * 0.665;
            let font = chrome::font(t.title).tabular();
            cx.draw_text_styled(next(), Point::new(x, top), size, font, ink);
            y += line_height(t.title);
            for tone in self.tones.iter() {
                let ink = match tone {
                    Some(tone) if !state.contains(NodeFlags::DISABLED) => tone.colors(&theme).1,
                    _ => muted,
                };
                Self::line(cx, next(), Point::new(x, y), t.caption, ink);
                y += line_height(t.caption);
            }
        });
    }

    fn event(
        &mut self,
        cx: &mut Cx<'_>,
        event: &Event,
        bounds: Rect,
        state: NodeFlags,
    ) -> Propagation {
        if self.click.is_none() || state.contains(NodeFlags::DISABLED) {
            return Propagation::Continue;
        }
        match *event {
            Event::PointerDown {
                button: MouseButton::Left,
                ..
            } => self.pressed = true,
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if self.pressed => {
                self.pressed = false;
                if bounds.contains(pos) {
                    self.run(cx);
                }
            }
            Event::PointerCancel if self.pressed => self.pressed = false,
            Event::KeyDown {
                key: Key::Enter | Key::Space,
                modifiers,
            } if modifiers.is_empty() && state.contains(NodeFlags::FOCUSED) => self.run(cx),
            _ => return Propagation::Continue,
        }
        cx.request_paint();
        Propagation::Stop
    }

    #[cfg(feature = "a11y")]
    fn accessibility(&self, _: Rect, _: NodeFlags) -> Option<sagui_core::accesskit::Node> {
        use sagui_core::accesskit::{Action, Node, Role};
        let button = self.click.is_some();
        let mut node = Node::new(if button { Role::Button } else { Role::Group });
        node.set_label(self.spoken());
        if button {
            node.add_action(Action::Click);
        }
        Some(node)
    }

    #[cfg(feature = "a11y")]
    fn on_accessibility_action(
        &mut self,
        cx: &mut Cx<'_>,
        request: &sagui_core::accesskit::ActionRequest,
        _: Rect,
        state: NodeFlags,
    ) {
        if request.action == sagui_core::accesskit::Action::Click
            && !state.contains(NodeFlags::DISABLED)
        {
            self.run(cx);
        }
    }
}
