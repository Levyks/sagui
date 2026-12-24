//! What controls share visually: field frames, focus rings, check boxes, rows and
//! floating surfaces. Every size and colour comes from the theme, so a widget that
//! paints through here follows `.radius(..)`, `.density(..)` and both presets.

use crate::CheckState;
use sagui_core::color::Color;
use sagui_core::geometry::{Point, Rect, RoundedRect, Size};
use sagui_core::render::PaintCx;
use sagui_core::style::{FontFamily, FontSpec, TextStyle, Theme};
use sagui_core::tree::{NodeFlags, TreeLayoutCx};

pub(crate) fn rounded(rect: Rect, radius: f32) -> RoundedRect {
    RoundedRect::from_rect(rect, f64::from(radius))
}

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
pub(crate) fn field(cx: &mut PaintCx<'_>, bounds: Rect, state: NodeFlags, invalid: bool) {
    field_with(cx, bounds, state, invalid, false, |_| {});
}

/// [`field`], with `inside` painting over the background and under the outline.
/// A `read_only` field has a hairline around it until it is focused.
pub(crate) fn field_with(
    cx: &mut PaintCx<'_>,
    bounds: Rect,
    state: NodeFlags,
    invalid: bool,
    read_only: bool,
    inside: impl FnOnce(&mut PaintCx<'_>),
) {
    let theme = cx.theme();
    let (c, input) = (theme.colors, theme.input);
    let disabled = state.contains(NodeFlags::DISABLED);
    let focused = state.contains(NodeFlags::FOCUSED) && !disabled;
    if focused {
        let ring = f64::from(input.ring_width);
        cx.stroke_rounded_rect(
            rounded(bounds.inflate(ring, ring), input.radius + input.ring_width),
            // The ring agrees with the edge inside it.
            if invalid {
                c.danger.with_alpha(c.focus_soft.a)
            } else {
                c.focus_soft
            },
            ring,
        );
    }
    let shape = rounded(bounds, input.radius);
    let (fill, edge) = match () {
        () if disabled => (c.disabled_fill, c.hairline),
        () if invalid => (c.surface, c.danger),
        () if focused => (c.surface, c.focus_ring),
        () if read_only => (c.surface, c.hairline),
        () if state.contains(NodeFlags::HOVERED) => (c.surface, c.control),
        () => (c.surface, c.field),
    };
    cx.fill_rounded_rect(shape, fill);
    inside(cx);
    cx.stroke_rounded_rect(shape, edge, 1.0);
    if c.field_bottom != c.field && !disabled && !invalid && (focused || !read_only) {
        let inset = f64::from(input.radius) * 0.5;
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
    let theme = cx.theme();
    let (c, check) = (theme.colors, theme.check);
    let half = f64::from(check.size) * 0.5;
    let shape = rounded(
        Rect::new(
            center.x - half,
            center.y - half,
            center.x + half,
            center.y + half,
        ),
        check.radius,
    );
    if state == CheckState::Unchecked {
        let (fill, edge) = match () {
            () if disabled => (c.disabled_fill, c.field),
            () if hovered => (c.hover, c.text),
            () => (c.surface, c.control),
        };
        cx.fill_rounded_rect(shape, fill);
        cx.stroke_rounded_rect(shape, edge, 1.0);
        return;
    }
    let (fill, ink) = if disabled {
        (c.field, c.surface)
    } else {
        (c.accent, c.on_accent)
    };
    cx.fill_rounded_rect(shape, fill);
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
    let theme = cx.theme();
    let (c, row) = (theme.colors, theme.row);
    let fill = match () {
        () if selected && focused => c.selection,
        () if selected => c.selection_inactive,
        () if hovered => c.hover,
        () => return,
    };
    cx.fill_rounded_rect(rounded(rect, row.radius), fill);
    if selected && row.accent_bar > 0.0 {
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
pub(crate) const SHADOW: f64 = 6.0;

/// The surface of a menu, dropdown, tooltip card, toast or dialog: raised fill, faint
/// outline and a shadow made of offset rounded rectangles, without blur.
pub(crate) fn floating(cx: &mut PaintCx<'_>, bounds: Rect) {
    let theme = cx.theme();
    let (c, radius) = (theme.colors, theme.floating.radius);
    // Widest and faintest first. Each layer adds to the ones under it.
    for (spread, drop, share) in [(3.0, 3.0, 5), (1.5, 2.0, 4), (0.5, 1.0, 3)] {
        let shape = Rect::new(
            bounds.x0 - spread,
            bounds.y0 - spread + drop,
            bounds.x1 + spread,
            bounds.y1 + spread + drop,
        );
        let color: Color = c.shadow.with_alpha(c.shadow.a / share / 2);
        cx.fill_rounded_rect(rounded(shape, radius + spread as f32), color);
    }
    let shape = rounded(bounds, radius);
    cx.fill_rounded_rect(shape, c.surface_raised);
    cx.stroke_rounded_rect(shape, c.hairline, 1.0);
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

/// Height of a checkbox, radio, switch or slider whose content is `content`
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
