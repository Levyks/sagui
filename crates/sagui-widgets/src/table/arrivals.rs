//! Counting the rows that arrive, for `ScrollHandle::unseen`.
use super::grid::{Inner, Plugin};
use super::model::Model;
use crate::engine::Status;
use crate::scroll::Arrivals;
use sagui_core::tree::TreeLayoutCx;

/// Installed with a scroll handle: the rows new ones are counted from.
#[derive(Default)]
pub(crate) struct Newest(Vec<u64>);

struct Rows<'a> {
    marks: &'a mut Vec<u64>,
    model: &'a dyn Model,
}

impl Arrivals for Rows<'_> {
    fn mark(&mut self, rows: &[usize]) {
        *self.marks = rows.iter().filter_map(|&r| self.model.token(r)).collect();
    }

    fn through(&self) -> Option<usize> {
        self.marks.iter().find_map(|&t| self.model.through(t))
    }
}

impl Plugin for Newest {
    fn arrange(&mut self, table: &mut Inner, _cx: &mut TreeLayoutCx<'_>) {
        let core = &table.core;
        let end = core.scroll.y + core.body.height() + 0.5;
        let lines = &core.lines;
        let seen = table.frame.iter().rev().find_map(|shown| {
            (lines.top(shown.line) + lines.height(shown.line) <= end).then_some(shown.row?)
        });
        let (len, loading) = (core.rows, core.status == Status::Loading);
        let mut link = std::mem::take(&mut table.core.link);
        if len > 0 {
            let mut rows = Rows {
                marks: &mut self.0,
                model: &*table.model,
            };
            link.arrivals(&mut rows, len, seen.unwrap_or(0));
        } else if !loading {
            link.emptied();
        }
        table.core.link = link;
    }
}
