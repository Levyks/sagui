//! A table as tall as its rows, for `.max_rows()`.
use super::grid::{Inner, Plugin};
use sagui_core::{style::Theme, tree::TreeLayoutCx};

struct RowsHeight {
    rows: usize,
    /// What the last layout found the rows to need.
    want: Option<f64>,
}

pub(crate) fn plugin(rows: usize) -> Box<dyn Plugin> {
    Box::new(RowsHeight { rows, want: None })
}

impl Plugin for RowsHeight {
    fn height(&self, table: &Inner, theme: &Theme) -> Option<f64> {
        // Before the first layout, as if every row had the theme's height.
        Some(self.want.unwrap_or_else(|| {
            let core = &table.core;
            let row = core.row_height.unwrap_or(f64::from(theme.row.height));
            let rows = core.line_count().clamp(1, self.rows) as f64;
            f64::from(theme.table.header_height)
                + row * (rows + f64::from(u8::from(core.has_footer)))
                + 2. * core.border
        }))
    }

    fn arrange(&mut self, table: &mut Inner, cx: &mut TreeLayoutCx<'_>) {
        let core = &table.core;
        let count = core.line_count();
        let extra = table.slot_height > 0.;
        let slot = table.slot_height + 2. * core.look.pad;
        let (body, strip, footer) = if core.rows == 0 {
            // Room for the empty, loading or failed view.
            let room = 2. * core.look.row;
            (if extra { slot.max(room) } else { room }, 0., 0.)
        } else {
            let body = if self.rows < count {
                core.lines.top(self.rows)
            } else {
                core.lines.total()
            };
            let footer = if core.has_footer { core.look.row } else { 0. };
            (body, if extra { slot } else { 0. }, footer)
        };
        let bar = if core.columns.max_scroll() > 0.5 {
            core.look.bar
        } else {
            0.
        };
        let want = (core.look.header + body + bar + strip + footer + 2. * core.border).ceil();
        if self.want.is_none_or(|was| (was - want).abs() > 0.5) {
            self.want = Some(want);
            // Measure again with it, before this frame if it can be.
            table.wake();
            cx.request_second_pass();
        }
    }
}
