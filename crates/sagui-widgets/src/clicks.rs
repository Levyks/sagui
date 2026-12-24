//! A double click needs both presses on the same row. Rows can move between the
//! two, and the host counts clicks by place and time alone.

use sagui_core::geometry::Point;

/// What the last press of a widget was on.
#[derive(Default)]
pub(crate) struct Clicks(Option<(u64, Point, u8)>);

impl Clicks {
    /// A press on the row `id`, which the host says is click `count`. Returns the
    /// count to act on, or `None` when nothing is to happen: the pointer stayed put
    /// and another row came under it, so the row that was meant has gone elsewhere.
    pub(crate) fn press(&mut self, id: u64, pos: Point, count: u8) -> Option<u8> {
        let count = match self.0 {
            Some((last, _, before)) if count > 1 && last == id => count.min(before + 1),
            Some((_, at, _))
                if count > 1 && (at.x - pos.x).abs() <= 4.0 && (at.y - pos.y).abs() <= 4.0 =>
            {
                self.0 = None;
                return None;
            }
            _ => 1,
        };
        self.0 = Some((id, pos, count));
        Some(count)
    }

    /// A press on something that is not a row.
    pub(crate) fn clear(&mut self) {
        self.0 = None;
    }
}
