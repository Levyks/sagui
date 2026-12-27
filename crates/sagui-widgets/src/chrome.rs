//! What controls share visually: field frames, focus rings, check boxes, rows and
//! floating surfaces. Every size and colour comes from the theme, so a widget that
//! paints through here follows `.radius(..)`, `.density(..)` and both presets.

use crate::CheckState;
use crate::checkbox::CheckStyle;
use sagui_core::animation::Lerp;
use sagui_core::color::Color;
use sagui_core::geometry::{BoxConstraints, Point, Rect, RoundedRect, Size};
use sagui_core::render::PaintCx;
use sagui_core::style::{Colors, FontFamily, FontSpec, TextStyle, Theme};
use sagui_core::tree::{NodeFlags, TreeLayoutCx};

pub(crate) fn rounded(rect: Rect, radius: f32) -> RoundedRect {
    RoundedRect::from_rect(rect, f64::from(radius))
}

/// What the `.style(...)` of a control left: one thin pointer. The method wraps
/// the closure in all that only a styled control needs, so that the others do
/// not carry it.
pub(crate) type Restyle<F> = Option<std::rc::Rc<Box<F>>>;

/// Keyboard focus around a button-like control: a ring outside, after a gap.
/// `radius` is the control's own corner.
pub(crate) fn focus_ring(cx: &mut PaintCx<'_>, bounds: Rect, radius: f32) {
    let theme = cx.theme();
    let (gap, width) = (theme.button.focus_gap, theme.button.focus_width);
    let color = theme.colors.focus_ring;
    let outset = f64::from(gap + width);
    cx.stroke_rounded_rect(
        rounded(bounds.inflate(outset, outset), radius + gap + width),
        color,
        f64::from(width),
    );
}

/// The box of an input, select or date field: background, outline, the stronger
/// bottom edge of the Windows theme, and the focused, invalid and disabled looks.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub(crate) fn field(cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags, invalid: bool) {
    field_with(cx, bounds, state, invalid, false, &None, |_, _| {});
}

/// [`field`], with `inside` painting over the background and under the outline,
/// in the style that `restyle` gave.
/// A `read_only` field has a hairline around it until it is focused.
pub(crate) fn field_with(
    cx: &mut PaintCx<'_>,
    bounds: Rect,
    state: NodeFlags,
    invalid: bool,
    read_only: bool,
    restyle: &crate::textbox::InputRestyle,
    inside: impl FnOnce(&mut PaintCx<'_>, &crate::textbox::InputStyle),
) {
    let theme = cx.theme();
    let (c, input) = (theme.colors, theme.input);
    let disabled = state.contains(NodeFlags::DISABLED);
    let focused = state.contains(NodeFlags::FOCUSED) && !disabled;
    let (fill, edge) = match () {
        () if disabled => (c.disabled_fill, c.hairline),
        () if invalid => (c.surface, c.danger),
        () if focused => (c.surface, c.focus_ring),
        () if read_only => (c.surface, c.hairline),
        () if state.contains(NodeFlags::HOVERED) => (c.surface, c.control),
        () => (c.surface, c.field),
    };
    let mut style = crate::textbox::InputStyle {
        background: fill,
        border: edge,
        radius: input.radius.into(),
    };
    if let Some(restyle) = restyle {
        style = restyle(style, theme, state, invalid);
    }
    let radius = style.radius as f32;
    if focused {
        let ring = f64::from(input.ring_width);
        cx.stroke_rounded_rect(
            rounded(bounds.inflate(ring, ring), radius + input.ring_width),
            // The ring agrees with the edge inside it.
            if invalid {
                c.danger.with_alpha(c.focus_soft.a)
            } else {
                c.focus_soft
            },
            ring,
        );
    }
    let shape = rounded(bounds, radius);
    cx.fill_rounded_rect(shape, style.background);
    inside(cx, &style);
    cx.stroke_rounded_rect(shape, style.border, 1.0);
    if c.field_bottom != c.field && !disabled && !invalid && (focused || !read_only) {
        let inset = f64::from(radius) * 0.5;
        let (color, height) = if focused {
            (c.focus_ring, 2.0)
        } else {
            (c.field_bottom, 1.0)
        };
        cx.fill_rect(
            Rect::new(
                bounds.x0 + inset,
                bounds.y1 - height,
                bounds.x1 - inset,
                bounds.y1,
            ),
            color,
        );
    }
}

/// A check box of the theme's size centred on `center`.
pub(crate) fn check_box(
    cx: &mut PaintCx<'_>,
    center: Point,
    state: CheckState,
    disabled: bool,
    hovered: bool,
) {
    check_box_lit(cx, center, state, disabled, f64::from(u8::from(hovered)));
}

/// [`check_box`] with the hover look partly there, from 0 to 1.
pub(crate) fn check_box_lit(
    cx: &mut PaintCx<'_>,
    center: Point,
    state: CheckState,
    disabled: bool,
    hover: f64,
) {
    let style = check_style(cx.theme(), state, disabled, hover);
    paint_check(cx, center, state, style);
}

/// The colours and corner the theme gives a check box.
pub(crate) fn check_style(
    theme: &Theme,
    state: CheckState,
    disabled: bool,
    hover: f64,
) -> CheckStyle {
    let c = theme.colors;
    let (background, border, mark) = match () {
        () if state == CheckState::Unchecked && disabled => {
            (c.disabled_fill, Some(c.field), c.surface)
        }
        () if state == CheckState::Unchecked => (
            mix(c.surface, c.hover, hover),
            Some(mix(c.control, c.text, hover)),
            c.on_accent,
        ),
        () if disabled => (c.field, None, c.surface),
        () => (c.accent, None, c.on_accent),
    };
    CheckStyle {
        background,
        border,
        mark,
        radius: theme.check.radius.into(),
    }
}

pub(crate) fn paint_check(
    cx: &mut PaintCx<'_>,
    center: Point,
    state: CheckState,
    style: CheckStyle,
) {
    let check = cx.theme().check;
    let half = f64::from(check.size) * 0.5;
    let square = Rect::new(
        center.x - half,
        center.y - half,
        center.x + half,
        center.y + half,
    );
    let shape = RoundedRect::from_rect(square, style.radius);
    cx.fill_rounded_rect(shape, style.background);
    if let Some(edge) = style.border {
        cx.stroke_rounded_rect(shape, edge, 1.0);
    }
    if state == CheckState::Unchecked {
        return;
    }
    let ink = style.mark;
    let unit = f64::from(check.size) / 16.0;
    let at = |x: f64, y: f64| Point::new(center.x + x * unit, center.y + y * unit);
    let width = 1.8 * unit;
    if state == CheckState::Mixed {
        cx.draw_line(at(-3.5, 0.0), at(3.5, 0.0), ink, width);
    } else {
        cx.draw_line(at(-3.6, 0.2), at(-1.1, 2.7), ink, width);
        cx.draw_line(at(-1.1, 2.7), at(3.6, -2.4), ink, width);
    }
}

/// Selection or hover behind a list, table or tree row. `focused` is whether the
/// widget holding the row has the focus.
pub(crate) fn row(cx: &mut PaintCx<'_>, rect: Rect, focused: bool, selected: bool, hovered: bool) {
    if let Some(fill) = row_color(&cx.theme().colors, focused, selected, hovered) {
        cx.fill_rounded_rect(rounded(rect, cx.theme().row.radius), fill);
    }
    if selected {
        accent_bar(cx, rect, focused);
    }
}

pub(crate) fn row_color(c: &Colors, focused: bool, selected: bool, hovered: bool) -> Option<Color> {
    match () {
        () if selected && focused => Some(c.selection),
        () if selected => Some(c.selection_inactive),
        () => hovered.then_some(c.hover),
    }
}

/// The mark at the start of a selected row, in themes that have one.
pub(crate) fn accent_bar(cx: &mut PaintCx<'_>, rect: Rect, focused: bool) {
    let (c, row) = (cx.theme().colors, cx.theme().row);
    if row.accent_bar > 0.0 {
        let inset = rect.height() * 0.25;
        let bar = Rect::new(
            rect.x0,
            rect.y0 + inset,
            rect.x0 + f64::from(row.accent_bar),
            rect.y1 - inset,
        );
        let color = if focused { c.accent } else { c.muted };
        cx.fill_rounded_rect(rounded(bar, row.accent_bar * 0.5), color);
    }
}

/// How far the shadow of [`floating`] reaches past the surface. A widget that uses it
/// returns `bounds.inflate(SHADOW, SHADOW)` from `paint_bounds`.
pub(crate) use sagui_core::render::FLOATING_SHADOW as SHADOW;

/// The surface of a menu, dropdown, tooltip card, toast or dialog. See
/// [`PaintCx::draw_floating`].
pub(crate) fn floating(cx: &mut PaintCx<'_>, bounds: Rect) {
    cx.draw_floating(bounds);
}

/// The face a theme text style is measured and drawn with.
pub(crate) fn font(style: TextStyle) -> FontSpec {
    FontSpec::new(FontFamily::default(), style.weight)
}

/// The size of one line of `text` in `style`.
pub(crate) fn measure(cx: &TreeLayoutCx<'_>, text: &str, style: TextStyle) -> Size {
    cx.measure_text_styled(text, f64::from(style.size), &font(style))
}

/// Draws one line of `text` in `style`, starting at `x` and centred on `center_y`.
pub(crate) fn text(
    cx: &mut PaintCx<'_>,
    text: impl Into<String>,
    x: f64,
    center_y: f64,
    style: TextStyle,
    color: Color,
) {
    // Desktop faces put a line at about 4/3 of the font size.
    let y = center_y - f64::from(style.size) * 0.665;
    cx.draw_text_styled(
        text,
        Point::new(x, y),
        f64::from(style.size),
        font(style),
        color,
    );
}

/// Controls this tall or taller are being used by touch.
const TOUCH_HEIGHT: f32 = 40.0;

/// Height of the row of a checkbox, radio or switch. With a label it is at
/// least as tall as the other controls, a comfortable target that lines up with
/// a button or input beside it; a mark on its own stays small.
pub(crate) fn labelled_height(theme: &Theme, content: f64, label: &str) -> f64 {
    if label.is_empty() {
        choice_height(theme, content)
    } else {
        content.max(theme.metrics.control_height.into())
    }
}

/// How much room rows leave at the right of a view that scrolls, so that their
/// fill and contents end before the thumb, also when it widens under the pointer.
pub(crate) fn scrollbar_gutter(theme: &Theme) -> f64 {
    f64::from(theme.scrollbar.hover_width + theme.scrollbar.width * 0.5)
}

/// Height of a slider, or of a mark without a label, whose content is `content`
/// tall. Only the touch density grows them, to a finger-sized target.
pub(crate) fn choice_height(theme: &Theme, content: f64) -> f64 {
    let control = theme.metrics.control_height;
    if control >= TOUCH_HEIGHT {
        content.max(control.into())
    } else {
        content
    }
}

/// Centre of a `width` by `height` mark at the left of `bounds`, vertically
/// centred, with its top edge on a whole physical pixel so that it stays crisp.
pub(crate) fn mark_center(bounds: Rect, width: f64, height: f64, scale: f64) -> Point {
    let snap = |v: f64| (v * scale).round() / scale;
    Point::new(
        snap(bounds.x0) + width * 0.5,
        snap(bounds.y0 + (bounds.height() - height) * 0.5) + height * 0.5,
    )
}

/// Where the mark and the text of a checkbox, radio button or switch go. The text
/// wraps in the width it gets, with the mark beside its first line.
#[derive(Default)]
pub(crate) struct Choice {
    lines: Vec<String>,
    /// The widest line, and the height of one.
    text: Size,
    mark: Size,
    /// From the left of the mark to the text.
    lead: f64,
    font: f64,
    pitch: f64,
    scale: f64,
    unfit: f64,
}

impl Choice {
    pub fn measure(
        &mut self,
        cx: &TreeLayoutCx<'_>,
        text: &str,
        font: Option<f64>,
        mark: Size,
        constraints: BoxConstraints,
    ) -> Size {
        let theme = cx.theme();
        self.font = font.unwrap_or_else(|| f64::from(theme.typography.body.size));
        self.pitch = self.font * 1.4;
        self.scale = cx.dpi_scale();
        self.mark = mark;
        self.lead = mark.width + f64::from(theme.check.gap);
        let room = constraints.max.width - self.lead + 0.01;
        let width = |line: &str| cx.measure_text(line, self.font).width;
        self.text = cx.measure_text(text, self.font);
        self.lines.clear();
        if self.text.width <= room {
            self.lines.push(text.to_owned());
        } else {
            self.lines = crate::rich_text::broken(text, true, &|line| width(line) <= room);
            self.text = Size::new(
                self.lines
                    .iter()
                    .map(|line| width(line))
                    .fold(0.0, f64::max),
                cx.measure_text("Ag", self.font).height,
            );
        }
        self.unfit = cx.cut_off(self.lead + self.text.width, constraints);
        // The first line is where the only one would be.
        let row = labelled_height(theme, self.text.height.max(mark.height), text);
        constraints.constrain(Size::new(self.lead + self.text.width, row + self.more()))
    }

    /// How much taller the lines after the first make it.
    fn more(&self) -> f64 {
        self.lines.len().saturating_sub(1) as f64 * self.pitch
    }

    /// The part of `bounds` with the mark and the first line.
    fn row(&self, bounds: Rect) -> Rect {
        Rect::new(bounds.x0, bounds.y0, bounds.x1, bounds.y1 - self.more())
    }

    pub fn control_box(&self, size: Size) -> (f64, f64) {
        (0.0, size.height - self.more())
    }

    pub fn unfit_width(&self) -> f64 {
        self.unfit
    }

    pub fn mark_center(&self, bounds: Rect) -> Point {
        mark_center(
            self.row(bounds),
            self.mark.width,
            self.mark.height,
            self.scale,
        )
    }

    pub fn paint_text(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags) {
        let c = cx.theme().colors;
        let color = if state.contains(NodeFlags::DISABLED) {
            c.disabled_text
        } else {
            c.text
        };
        let mut row = self.row(bounds);
        for line in &self.lines {
            choice_text(cx, row, self.lead, line, self.text, self.font, color);
            row.y0 += self.pitch;
            row.y1 += self.pitch;
        }
    }
}

/// The text beside a check mark, starting `inset` from the left of `bounds` and
/// clipped to them when it does not fit.
pub(crate) fn choice_text(
    cx: &mut PaintCx<'_>,
    bounds: Rect,
    inset: f64,
    text: &str,
    text_size: Size,
    font_size: f64,
    color: Color,
) {
    let origin = Point::new(
        bounds.x0 + inset,
        bounds.y0 + (bounds.height() - text_size.height) * 0.5,
    );
    let paint = |cx: &mut PaintCx<'_>| cx.draw_text(text.to_owned(), origin, font_size, color);
    if text_size.width > (bounds.x1 - origin.x).max(0.0) + 0.5 {
        cx.with_clip(bounds, paint);
    } else {
        paint(cx);
    }
}

/// `from` turning into `to`. A colour that is fully transparent takes the hue of
/// the other, so that nothing passes through black.
pub(crate) fn mix(from: Color, to: Color, t: f64) -> Color {
    let from = if from.a == 0 { to.with_alpha(0) } else { from };
    let to = if to.a == 0 { from.with_alpha(0) } else { to };
    from.lerp(&to, t)
}
