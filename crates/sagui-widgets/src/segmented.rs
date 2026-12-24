//! [`Segmented`]: one typed value chosen from a strip of segments.

use crate::radio::{ChoiceState, Choices, IntoOptions, Look, choice_methods, insert_choices};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::NodeId;
use sagui_core::reactive::Bind;
use sagui_core::render::{Icon, PaintCx};
use sagui_core::style::Theme;
use sagui_core::tree::{NodeFlags, TreeLayoutCx, UiTree, View};

/// A strip of segments for one typed value, made by [`segmented`].
pub struct Segmented<T: 'static> {
    modifiers: sagui_core::tree::Modifiers,
    choices: Choices<T>,
}

/// Segments side by side, choosing the value of `selected`.
///
/// It is a radio group to the keyboard and to assistive technology: one Tab
/// stop, Left and Right move the choice, Home and End jump. Segments show no text
/// until [`label`](Segmented::label) says what to show.
///
/// The control is as wide as its content. When the parent makes it wider, the
/// extra width is split evenly between the segments.
///
/// ```ignore
/// segmented(["Day", "Week", "Month"], period).label(|p| p)
/// ```
pub fn segmented<T: Clone + PartialEq + Default + 'static, M>(
    options: impl IntoOptions<T, M>,
    selected: impl Bind<T>,
) -> Segmented<T> {
    Segmented {
        modifiers: Default::default(),
        choices: Choices::new(options.into_options(), selected.bind()),
    }
}

impl<T: Clone + PartialEq + Default + 'static> Segmented<T> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
    choice_methods!();

    /// An icon before the text of each segment.
    pub fn icon(mut self, f: impl Fn(&T) -> Option<Icon> + 'static) -> Self {
        self.choices.icon = Some(Box::new(f));
        self
    }
}

impl<T: Clone + PartialEq + Default + 'static> View for Segmented<T> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        let id = insert_choices(tree, self.choices, SegmentLook::default());
        modifiers.apply(tree, id)
    }
}

#[derive(Default)]
struct SegmentLook {
    /// Natural width of each segment.
    widths: Vec<f64>,
    text_sizes: Vec<Size>,
    /// Space between the outline and the segments.
    inset: f64,
}

/// Fill and ink of one segment.
fn colors(
    theme: &Theme,
    selected: bool,
    hovered: bool,
    disabled: bool,
) -> (Option<sagui_core::color::Color>, sagui_core::color::Color) {
    let c = theme.colors;
    match () {
        () if selected && disabled => (Some(c.disabled_fill), c.disabled_text),
        () if selected => (Some(c.accent), c.on_accent),
        () if disabled => (None, c.disabled_text),
        () if hovered => (Some(c.hover), c.text),
        () => (None, c.text),
    }
}

impl Look for SegmentLook {
    #[cfg(feature = "a11y")]
    fn horizontal(&self) -> bool {
        true
    }

    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        state: &ChoiceState,
        _constraints: BoxConstraints,
    ) -> Size {
        let theme = *cx.theme();
        let font = f64::from(theme.typography.body.size);
        let icon = f64::from(theme.metrics.icon_size);
        let padding = f64::from(theme.button.padding_x);
        self.inset = f64::from(theme.metrics.gap_label) * 0.5;
        self.text_sizes = state
            .labels
            .iter()
            .map(|label| cx.measure_text(label, font))
            .collect();
        self.widths = self
            .text_sizes
            .iter()
            .zip(&state.icons)
            .map(|(text, glyph)| {
                let mut width = text.width + padding * 2.0;
                if glyph.is_some() {
                    width += icon;
                    if text.width > 0.0 {
                        width += crate::button::gap(&theme);
                    }
                }
                width
            })
            .collect();
        Size::new(
            self.widths.iter().sum::<f64>() + self.inset * 2.0,
            theme.button.height.into(),
        )
    }

    fn item_rect(&self, bounds: Rect, index: usize) -> Rect {
        let Some(&width) = self.widths.get(index) else {
            return Rect::ZERO;
        };
        let natural = self.widths.iter().sum::<f64>() + self.inset * 2.0;
        let extra = ((bounds.width() - natural) / self.widths.len() as f64).max(0.0);
        let x = bounds.x0
            + self.inset
            + self.widths[..index].iter().sum::<f64>()
            + extra * index as f64;
        Rect::new(
            x,
            bounds.y0 + self.inset,
            x + width + extra,
            bounds.y1 - self.inset,
        )
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: &ChoiceState, flags: NodeFlags) {
        let theme = *cx.theme();
        let c = theme.colors;
        let radius = theme.button.radius;
        let font = f64::from(theme.typography.body.size);
        let icon = f64::from(theme.metrics.icon_size);
        let disabled = flags.contains(NodeFlags::DISABLED);
        let frame = crate::chrome::rounded(bounds, radius);
        cx.fill_rounded_rect(frame, c.surface);
        cx.stroke_rounded_rect(frame, if disabled { c.hairline } else { c.field }, 1.0);
        let inner = (radius - self.inset as f32).max(0.0);
        for (i, text) in self.text_sizes.iter().enumerate().take(state.len()) {
            let area = self.item_rect(bounds, i);
            let (fill, ink) = colors(
                &theme,
                state.selected == Some(i),
                state.hovered == Some(i),
                disabled || state.disabled[i],
            );
            if let Some(fill) = fill {
                cx.fill_rounded_rect(crate::chrome::rounded(area, inner), fill);
            }
            let glyph = state.icons[i];
            let lead = match glyph {
                Some(_) if text.width > 0.0 => icon + crate::button::gap(&theme),
                Some(_) => icon,
                None => 0.0,
            };
            let x = area.x0 + (area.width() - lead - text.width) * 0.5;
            let paint = |cx: &mut PaintCx<'_>| {
                if let Some(glyph) = glyph {
                    let y = area.center().y - icon * 0.5;
                    cx.draw_icon(glyph, Rect::new(x, y, x + icon, y + icon), ink);
                }
                let y = area.center().y - text.height * 0.5;
                cx.draw_text(state.labels[i].clone(), Point::new(x + lead, y), font, ink);
            };
            if lead + text.width > area.width() + 0.5 {
                cx.with_clip(area, paint);
            } else {
                paint(cx);
            }
        }
        if flags.contains(NodeFlags::FOCUS_VISIBLE) {
            crate::chrome::focus_ring(cx, bounds, radius);
        }
    }
}
