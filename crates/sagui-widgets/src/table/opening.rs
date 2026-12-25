//! A click that activates a row, for `.activate_on_click()`.
use super::column::Kind;
use super::grid::{Inner, Line, Plugin};
use sagui_core::{
    event::{Event, MouseButton, Propagation},
    geometry::Point,
    tree::{CursorType, Cx, NodeFlags},
};

/// How far a press may wander and still be a click, as before a drag.
const SLOP: f64 = 4.;

#[derive(Default)]
struct Opening {
    /// The row and place of a press that may still be a click.
    press: Option<(u64, Point)>,
    /// The pointer is over a row that opens something.
    over: bool,
}

pub(crate) fn plugin() -> Box<dyn Plugin> {
    Box::<Opening>::default()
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

impl Plugin for Opening {
    fn event(
        &mut self,
        table: &mut Inner,
        cx: &mut Cx<'_>,
        event: &Event,
        _: NodeFlags,
    ) -> Option<Propagation> {
        match *event {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                click_count,
                modifiers,
            } => {
                self.press = None;
                let row = target(table, pos);
                // A check box or the like in a row has the press to itself:
                // the row is not selected either.
                if table.core.body.contains(pos) && cx.pressed_control_inside() {
                    return Some(Propagation::Stop);
                }
                if click_count == 1 && modifiers.is_empty() {
                    self.press = row.map(|(_, token)| (token, pos));
                }
            }
            Event::PointerMove { pos, .. } => {
                self.over = target(table, pos).is_some();
                self.press = self
                    .press
                    .filter(|(_, at)| (at.x - pos.x).abs() <= SLOP && (at.y - pos.y).abs() <= SLOP);
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                let (pressed, _) = self.press.take()?;
                // The row may have moved from under the pointer.
                if let Some((row, _)) = target(table, pos).filter(|&(_, token)| token == pressed) {
                    cx.request_layout();
                    table.model.activate(row);
                }
            }
            Event::PointerLeave | Event::PointerWheel { .. } => {
                self.over = false;
                self.press = None;
            }
            Event::PointerCancel | Event::PointerPan { .. } | Event::DragStart => self.press = None,
            _ => {}
        }
        None
    }

    fn cursor(&self) -> Option<CursorType> {
        self.over.then_some(CursorType::Pointer)
    }
}
