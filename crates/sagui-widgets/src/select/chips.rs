//! The chosen items of a multiple select, inside its field.

use super::field::Chosen;
use crate::rich_text::{TextTrimming, trim_line};
use sagui_core::{
    geometry::{Point, Rect},
    render::PaintCx,
    tree::TreeLayoutCx,
};

/// Lays out and paints chips. Behind a trait so that a single select does not
/// link it.
pub(crate) trait Strip {
    /// Places the chips in `width`, keeping room for `editor` DIP of typing
    /// space when it is not zero. Returns the height used.
    fn layout(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        chosen: &[Chosen],
        width: f64,
        editor: f64,
    ) -> f64;
    /// Where to type, from the area's corner.
    fn editor(&self) -> Rect;
    /// The remove buttons of the chips shown, from the area's corner, in the
    /// order of the items.
    #[cfg(feature = "a11y")]
    fn buttons(&self) -> Vec<Rect>;
    fn paint(
        &self,
        cx: &mut PaintCx<'_>,
        origin: Point,
        chosen: &[Chosen],
        highlighted: Option<usize>,
        disabled: bool,
    );
    /// The chip whose remove button is at `at`, from the area's corner.
    fn remove_at(&self, at: Point) -> Option<usize>;
}

struct Chip {
    rect: Rect,
    text: String,
}

struct Chips {
    max_rows: usize,
    placed: Vec<Chip>,
    /// "+3" for the chips that did not fit.
    rest: Option<(Rect, String)>,
    editor: Rect,
    text_height: f64,
}

pub(crate) fn strip(max_rows: usize) -> Box<dyn Strip> {
    Box::new(Chips {
        max_rows: max_rows.max(1),
        placed: Vec::new(),
        rest: None,
        editor: Rect::ZERO,
        text_height: 0.,
    })
}

/// The width of a chip's remove button: a square as tall as the chip.
fn button(chip: Rect) -> Rect {
    Rect::new(chip.x1 - chip.height(), chip.y0, chip.x1, chip.y1)
}

impl Strip for Chips {
    fn layout(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        chosen: &[Chosen],
        width: f64,
        editor: f64,
    ) -> f64 {
        let theme = cx.theme();
        let size = f64::from(theme.typography.body.size);
        let gap = f64::from(theme.metrics.gap_label);
        let height = f64::from(theme.input.height) - 2. * gap;
        let pad = f64::from(theme.metrics.gap_label) * 2.;
        self.text_height = cx.measure_text("Ag", size).height;
        self.placed.clear();
        self.rest = None;
        let (mut x, mut row) = (0., 0);
        let line = |row: usize| row as f64 * (height + gap);
        let count_width = |cx: &TreeLayoutCx<'_>, left: usize| {
            cx.measure_text(&format!("+{left}"), size).width + 2. * pad
        };
        for (i, item) in chosen.iter().enumerate() {
            let text_room = (width - pad - height).max(0.);
            let measure = |s: &str| cx.measure_text(s, size).width;
            let text = trim_line(
                &item.text,
                text_room,
                TextTrimming::CharacterEllipsis,
                &measure,
            );
            let wide = (pad + cx.measure_text(&text, size).width + height).min(width);
            if x > 0. && x + wide > width {
                if row + 1 == self.max_rows {
                    break;
                }
                row += 1;
                x = 0.;
            }
            // The last row must keep room for the count of those left out.
            let left = chosen.len() - i - 1;
            if row + 1 == self.max_rows
                && left > 0
                && !self.placed.is_empty()
                && x + wide + gap + count_width(cx, left) > width
            {
                break;
            }
            self.placed.push(Chip {
                rect: Rect::new(x, line(row), x + wide, line(row) + height),
                text,
            });
            x += wide + gap;
        }
        let left = chosen.len() - self.placed.len();
        if left > 0 {
            let wide = count_width(cx, left);
            let rect = Rect::new(x, line(row), x + wide, line(row) + height);
            self.rest = Some((rect, format!("+{left}")));
            x += wide + gap;
        }
        if editor > 0. {
            if x + editor > width && x > 0. && row + 1 < self.max_rows {
                row += 1;
                x = 0.;
            }
            let x0 = x.min((width - editor).max(0.));
            self.editor = Rect::new(x0, line(row), width, line(row) + height);
        } else {
            self.editor = Rect::ZERO;
        }
        line(row) + height
    }

    fn editor(&self) -> Rect {
        self.editor
    }

    #[cfg(feature = "a11y")]
    fn buttons(&self) -> Vec<Rect> {
        self.placed.iter().map(|chip| button(chip.rect)).collect()
    }

    fn paint(
        &self,
        cx: &mut PaintCx<'_>,
        origin: Point,
        chosen: &[Chosen],
        highlighted: Option<usize>,
        disabled: bool,
    ) {
        let theme = *cx.theme();
        let (colors, radius) = (theme.colors, theme.row.radius);
        let size = f64::from(theme.typography.body.size);
        let pad = f64::from(theme.metrics.gap_label) * 2.;
        let shift = |r: Rect| r + origin.to_vec2();
        let text_at = |r: Rect| Point::new(r.x0 + pad, r.center().y - self.text_height * 0.5);
        for (i, chip) in self.placed.iter().enumerate() {
            let rect = shift(chip.rect);
            let active = highlighted == Some(i);
            let shape = crate::chrome::rounded(rect, radius);
            let fill = if active {
                colors.selection
            } else {
                colors.hover
            };
            cx.fill_rounded_rect(shape, fill);
            if active {
                let width = f64::from(theme.button.focus_width);
                cx.stroke_rounded_rect(shape, colors.focus_ring, width);
            }
            let known = chosen.get(i).is_some_and(|c| c.known);
            let ink = match () {
                () if disabled => colors.disabled_text,
                () if known => colors.text,
                () => colors.muted,
            };
            cx.draw_text(chip.text.clone(), text_at(rect), size, ink);
            if !disabled {
                let center = button(rect).center();
                crate::icons::draw_close_x(
                    cx,
                    center,
                    f64::from(theme.metrics.icon_size) * 0.2,
                    colors.muted,
                );
            }
        }
        if let Some((rect, text)) = &self.rest {
            cx.draw_text(text.clone(), text_at(shift(*rect)), size, colors.muted);
        }
    }

    fn remove_at(&self, at: Point) -> Option<usize> {
        self.placed
            .iter()
            .position(|chip| button(chip.rect).contains(at))
    }
}
