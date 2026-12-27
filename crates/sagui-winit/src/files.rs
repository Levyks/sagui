//! Files dragged in from other applications. winit reports them one at a time and
//! without a position, so the tree gathers them and they are delivered once per turn
//! of the event loop, with the pointer position of that moment.

use crate::sys::window::Window;
use sagui_core::geometry::Point;
use sagui_core::tree::UiTree;
use std::time::Duration;

/// How often the pointer is asked for while files hover, where that is possible.
const POLL: Duration = Duration::from_millis(30);

/// Delivers what arrived. `last` is where the pointer was last reported, used where
/// it cannot be asked for. Returns when to look again, if files still hover.
pub(crate) fn flush(tree: &mut UiTree, window: &Window, last: Point) -> Option<Duration> {
    if !tree.files_waiting() {
        return None;
    }
    // During a drag the pointer belongs to the source, so no window event says
    // where it is.
    #[cfg(windows)]
    let asked = crate::win32::cursor_position(window);
    #[cfg(x11)]
    let asked = crate::x11::cursor_position(window);
    #[cfg(not(any(windows, x11)))]
    let asked: Option<crate::sys::dpi::PhysicalPosition<f64>> = None;
    let polls = asked.is_some();
    let pos = asked.map_or(last, |p| {
        crate::input::logical_point(p, window.scale_factor())
    });
    let hovering = tree.deliver_files(pos);
    if tree.needs_redraw() {
        window.request_redraw();
    }
    (polls && hovering).then_some(POLL)
}
