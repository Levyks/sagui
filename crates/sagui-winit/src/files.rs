//! Files dragged in from other applications. winit reports them one at a time and
//! without a position, so the tree gathers them and they are delivered once per turn
//! of the event loop, with the pointer position of that moment.

use sagui_core::geometry::Point;
use sagui_core::tree::UiTree;
use std::time::Duration;
use winit::window::Window;

/// How often the pointer is asked for while files hover, where that is possible.
const POLL: Duration = Duration::from_millis(30);

/// Delivers what arrived. `last` is where the pointer was last reported, used where
/// it cannot be asked for. Returns when to look again, if files still hover.
pub(crate) fn flush(tree: &mut UiTree, window: &Window, last: Point) -> Option<Duration> {
    if !tree.files_waiting() {
        return None;
    }
    #[cfg(windows)]
    let pos = crate::win32::cursor_position(window).map_or(last, |p| {
        crate::input::logical_point(p, window.scale_factor())
    });
    #[cfg(not(windows))]
    let pos = last;
    let hovering = tree.deliver_files(pos);
    if tree.needs_redraw() {
        window.request_redraw();
    }
    (cfg!(windows) && hovering).then_some(POLL)
}
