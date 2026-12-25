//! The names of the series with their colours, for `.legend()`.

use crate::palette::series_color;
use sagui::widget_prelude::*;

/// The dot and the space after it, then the space between two entries.
const DOT: f64 = 14.;
const GAP: f64 = 12.;

/// The entries as the last layout placed them.
#[derive(Default)]
pub(crate) struct Legend {
    /// Text and top left corner, from the chart's.
    entries: Vec<(String, Point)>,
    /// What the plot leaves free above it.
    pub height: f64,
}

/// What `.legend()` installs, so that a chart without it links none of this.
#[derive(Clone, Copy)]
pub(crate) struct LegendFns {
    pub arrange: fn(&mut Legend, &mut TreeLayoutCx<'_>, Vec<String>, f64, f64),
    pub paint: fn(&Legend, &mut PaintCx<'_>, Point, &[Option<Color>]),
}

pub(crate) const FNS: LegendFns = LegendFns { arrange, paint };

/// Places `texts` in lines of `line` height that end at the end of `width`.
fn arrange(
    legend: &mut Legend,
    cx: &mut TreeLayoutCx<'_>,
    texts: Vec<String>,
    width: f64,
    line: f64,
) {
    let size = f64::from(cx.theme().typography.caption.size);
    let room = (width - 8.).max(0.);
    legend.entries.clear();
    let (mut first, mut x, mut y) = (0, 0., 0.);
    for text in texts {
        let wide = DOT + cx.measure_text(&text, size).width.ceil();
        if x > 0. && x + GAP + wide > room {
            // A line that is full moves to the end.
            move_along(&mut legend.entries[first..], room - x);
            first = legend.entries.len();
            (x, y) = (0., y + line);
        }
        let left = if x > 0. { x + GAP } else { 0. };
        legend.entries.push((text, Point::new(left, y)));
        x = left + wide;
    }
    move_along(&mut legend.entries[first..], room - x);
    legend.height = if legend.entries.is_empty() {
        0.
    } else {
        y + line + 4.
    };
}

fn move_along(entries: &mut [(String, Point)], by: f64) {
    for (_, at) in entries {
        at.x += by.max(0.);
    }
}

fn paint(legend: &Legend, cx: &mut PaintCx<'_>, origin: Point, colors: &[Option<Color>]) {
    let theme = cx.theme();
    let size = f64::from(theme.typography.caption.size);
    let ink = theme.colors.muted;
    for (i, (text, at)) in legend.entries.iter().enumerate() {
        let at = Point::new(origin.x + at.x, origin.y + at.y);
        let color = colors
            .get(i)
            .copied()
            .flatten()
            .unwrap_or_else(|| series_color(cx.theme(), i));
        cx.fill_circle(Point::new(at.x + 4., at.y + size * 0.65), 4., color);
        cx.draw_text(text.clone(), Point::new(at.x + DOT, at.y), size, ink);
    }
}
