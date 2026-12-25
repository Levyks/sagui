//! A click that activates a row, for `.activate_on_click()` of the table and the
//! list.
use sagui_core::{
    event::{Event, MouseButton},
    geometry::Point,
};

/// How far a press may wander and still be a click, as before a drag.
const SLOP: f64 = 4.;

#[derive(Default)]
pub(crate) struct ClickOpen {
    /// The row and place of a press that may still be a click.
    press: Option<(u64, Point)>,
    /// The pointer is over a row that opens something.
    pub over: bool,
}

impl ClickOpen {
    /// Forgets the press, which a view in the row has to itself.
    pub fn forget(&mut self) {
        self.press = None;
    }

    /// The row that `event` clicks, if it ends a click. `target` is the row,
    /// with its token, that a click at a point would open.
    pub fn event(
        &mut self,
        event: &Event,
        target: impl Fn(Point) -> Option<(usize, u64)>,
    ) -> Option<usize> {
        match *event {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                click_count,
                modifiers,
            } => {
                self.press = None;
                if click_count == 1 && modifiers.is_empty() {
                    self.press = target(pos).map(|(_, token)| (token, pos));
                }
            }
            Event::PointerMove { pos, .. } => {
                self.over = target(pos).is_some();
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
                let (row, _) = target(pos).filter(|&(_, token)| token == pressed)?;
                return Some(row);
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
}
