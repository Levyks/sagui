//! [`Segmented`]: one typed value chosen from a strip of segments.

use crate::radio::{ChoiceState, Choices, IntoOptions, Look, choice_methods, insert_choices};
use sagui_core::color::Color;
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::NodeId;
use sagui_core::reactive::Bind;
use sagui_core::render::{Icon, PaintCx};
use sagui_core::style::{FontFamily, FontSpec, FontWeight, Theme};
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
    /// Both sides of the raised piece, from the left of the control.
    thumb: [sagui_core::animation::Transition; 2],
    /// Natural width of each segment.
    /// The width of each segment with its whole text and padding.
    natural: Vec<f64>,
    widths: Vec<f64>,
    /// The text of each segment as shown, and its size in both weights.
    shown: Vec<String>,
    shown_sizes: Vec<[Size; 2]>,
    unfit: f64,
    /// Each text at its normal and at its chosen weight.
    text_sizes: Vec<[Size; 2]>,
    /// Space between the outline and the segments.
    inset: f64,
}

/// The colours of the strip and its segments.
struct Palette {
    track: Color,
    /// The raised piece under the chosen segment, and its outline.
    piece: Color,
    piece_edge: Color,
    hover: Color,
}

/// A recessed track with a lighter piece on it. In dark mode the two are taken
/// further apart than `surface` and `disabled_fill`, which would sink the piece.
fn palette(theme: &Theme) -> Palette {
    let c = theme.colors;
    if theme.dark {
        Palette {
            track: c.window,
            piece: c.pressed,
            piece_edge: c.field,
            hover: c.hover,
        }
    } else {
        Palette {
            track: c.disabled_fill,
            piece: c.surface,
            piece_edge: c.hairline,
            hover: c.pressed,
        }
    }
}

fn font(weight: FontWeight) -> FontSpec {
    FontSpec::new(FontFamily::System, weight)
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
        let size = f64::from(theme.typography.body.size);
        let icon = f64::from(theme.metrics.icon_size);
        let padding = f64::from(theme.button.padding_x);
        self.inset = f64::from(theme.metrics.gap_label) * 0.5;
        self.text_sizes = state
            .labels
            .iter()
            .map(|label| {
                [FontWeight::Normal, FontWeight::Semibold]
                    .map(|weight| cx.measure_text_styled(label, size, &self::font(weight)))
            })
            .collect();
        // Room for the chosen weight, so choosing does not move the segments.
        self.natural = self
            .text_sizes
            .iter()
            .zip(&state.icons)
            .map(|([_, text], glyph)| {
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
        self.widths.clone_from(&self.natural);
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

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, state: &ChoiceState, bounds: Rect) {
        let theme = *cx.theme();
        let size = f64::from(theme.typography.body.size);
        let icon = f64::from(theme.metrics.icon_size);
        let gap = crate::button::gap(&theme);
        let padding = f64::from(theme.button.padding_x);
        let least = padding.min(f64::from(theme.metrics.gap_label));
        let available = bounds.width() - self.inset * 2.0;
        let dots = cx
            .measure_text_styled("...", size, &font(FontWeight::Semibold))
            .width;
        let lead = |i: usize, text: f64| match state.icons[i] {
            Some(_) if text > 0.0 => icon + gap,
            Some(_) => icon,
            None => 0.0,
        };
        // First the padding gives way, the same from every segment.
        let tight: Vec<f64> = self
            .natural
            .iter()
            .map(|w| w - (padding - least) * 2.0)
            .collect();
        let total: f64 = self.natural.iter().sum();
        let tight_total: f64 = tight.iter().sum();
        self.unfit = 0.0;
        if tight_total >= available {
            // Then the texts.
            let floor: Vec<f64> = self
                .text_sizes
                .iter()
                .enumerate()
                .map(|(i, [_, text])| lead(i, text.width) + text.width.min(dots) + least * 2.0)
                .collect();
            (self.widths, self.unfit) = crate::fit::share(&tight, &floor, available);
        } else if total > available {
            let kept = (available - tight_total) / (total - tight_total);
            self.widths = tight
                .iter()
                .zip(&self.natural)
                .map(|(t, n)| t + (n - t) * kept)
                .collect();
        } else {
            self.widths.clone_from(&self.natural);
        }
        self.shown.clone_from(&state.labels);
        self.shown_sizes.clone_from(&self.text_sizes);
        for (i, label) in state.labels.iter().enumerate() {
            let text = self.text_sizes[i][1].width;
            let room = self.widths[i] - least * 2.0 - lead(i, text);
            if text <= room + 0.5 {
                continue;
            }
            let semibold = font(FontWeight::Semibold);
            self.shown[i] = crate::rich_text::trim_line(
                label,
                room,
                crate::rich_text::TextTrimming::CharacterEllipsis,
                &|s| cx.measure_text_styled(s, size, &semibold).width,
            );
            let shown = &self.shown[i];
            self.shown_sizes[i] = [FontWeight::Normal, FontWeight::Semibold]
                .map(|weight| cx.measure_text_styled(shown, size, &font(weight)));
        }
    }

    fn cut(&self, index: usize) -> bool {
        self.shown.get(index).is_some_and(|s| s.ends_with("..."))
    }

    fn unfit_width(&self) -> f64 {
        self.unfit
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: &ChoiceState, flags: NodeFlags) {
        // With no room even for ellipses, what does not fit is not drawn.
        if self.unfit > 0.5 {
            cx.with_clip(bounds, |cx| self.draw(cx, bounds, state, flags));
        } else {
            self.draw(cx, bounds, state, flags);
        }
    }
}

impl SegmentLook {
    fn draw(&self, cx: &mut PaintCx<'_>, bounds: Rect, state: &ChoiceState, flags: NodeFlags) {
        let theme = *cx.theme();
        let c = theme.colors;
        let look = palette(&theme);
        let radius = theme.button.radius;
        let size = f64::from(theme.typography.body.size);
        let icon = f64::from(theme.metrics.icon_size);
        let disabled = flags.contains(NodeFlags::DISABLED);
        let frame = crate::chrome::rounded(bounds, radius);
        cx.fill_rounded_rect(frame, look.track);
        cx.stroke_rounded_rect(frame, c.hairline, 1.0);
        let inner = (radius - self.inset as f32).max(0.0);
        if let Some(chosen) = state.selected.filter(|&i| i < self.widths.len()) {
            let target = self.item_rect(bounds, chosen);
            let [x0, x1] = [(0, target.x0), (1, target.x1)].map(|(side, at)| {
                let slide = theme.motion.slide;
                let at = at - bounds.x0;
                bounds.x0 + self.thumb[side].toward(cx, chosen as u32, at, slide)
            });
            let area = Rect::new(x0, target.y0, x1, target.y1);
            let piece = crate::chrome::rounded(area, inner);
            cx.fill_rounded_rect(piece, look.piece);
            cx.stroke_rounded_rect(piece, look.piece_edge, 1.0);
            // The Windows look marks a choice with a short accent line.
            if theme.row.accent_bar > 0.0 && !(disabled || state.disabled[chosen]) {
                let height = f64::from(theme.button.focus_width);
                let x = area.center().x - icon * 0.5;
                let line = Rect::new(x, area.y1 - height, x + icon, area.y1);
                cx.fill_rounded_rect(
                    crate::chrome::rounded(line, (height * 0.5) as f32),
                    c.accent,
                );
            }
        }
        for (i, sizes) in self.shown_sizes.iter().enumerate().take(state.len()) {
            let area = self.item_rect(bounds, i);
            let selected = state.selected == Some(i);
            let off = disabled || state.disabled[i];
            if !selected && state.hovered == Some(i) && !off {
                cx.fill_rounded_rect(crate::chrome::rounded(area, inner), look.hover);
            }
            let ink = if off { c.disabled_text } else { c.text };
            let (weight, text) = if selected {
                (FontWeight::Semibold, sizes[1])
            } else {
                (FontWeight::Normal, sizes[0])
            };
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
                let origin = Point::new(x + lead, area.center().y - text.height * 0.5);
                cx.draw_text_styled(self.shown[i].clone(), origin, size, font(weight), ink);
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
