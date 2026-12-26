//! A click that activates a row, for `.activate_on_click()`.
use super::column::Kind;
use super::grid::{Inner, Line, Plugin};
use crate::click_open::ClickOpen;
use sagui_core::{
    event::{Event, MouseButton, Propagation},
    geometry::Point,
    tree::{CursorType, Cx, NodeFlags},
};

pub(crate) fn plugin() -> Box<dyn Plugin> {
    Box::<ClickOpen>::default()
}

/// The row that a click at `pos` would open: not in the header, the detail, the
/// check or chevron column or on the scroll bar, and enabled.
fn target(table: &Inner, pos: Point) -> Option<(usize, u64)> {
    let core = &table.core;
    let line = core.line_at(pos)?;
    let Line::Row(row) = core.line(line) else {
        return None;
    };
    let token = table.model.token(row)?;
    let detail = core.detail_heights.get(&token).copied().unwrap_or(0.);
    let plain = core
        .column_at(pos)
        .is_none_or(|column| core.specs[column].kind == Kind::Data);
    let bar = table
        .vbar
        .hit_track(core.body, pos, core.scroll.y, core.height_of_content());
    (plain
        && !bar
        && core.content_y(pos) <= core.lines.top(line) + core.lines.height(line) - detail
        && table.model.enabled(row))
    .then_some((row, token))
}

impl Plugin for ClickOpen {
    fn event(
        &mut self,
        table: &mut Inner,
        cx: &mut Cx<'_>,
        event: &Event,
        _: NodeFlags,
    ) -> Option<Propagation> {
        // A check box or the like in a row has the press to itself: the row is
        // not selected either.
        if let Event::PointerDown {
            pos,
            button: MouseButton::Left,
            ..
        } = *event
            && table.core.to_edges(table.core.body).contains(pos)
            && cx.pressed_control_inside()
        {
            self.forget();
            return Some(Propagation::Stop);
        }
        if let Some(row) = ClickOpen::event(self, event, |pos| target(table, pos)) {
            cx.request_layout();
            table.model.activate(row);
        }
        None
    }

    fn cursor(&self) -> Option<CursorType> {
        self.over.then_some(CursorType::Pointer)
    }
}
