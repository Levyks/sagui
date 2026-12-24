//! Files dragged in from other applications. winit reports them one at a time and
//! without a position, so they are gathered here and delivered once per turn of the
//! event loop, with the pointer position of that moment.

use sagui_core::event::Event;
use sagui_core::geometry::Point;
use sagui_core::tree::UiTree;
use std::path::PathBuf;
use std::time::Duration;
use winit::window::Window;

/// How often the pointer is asked for while files hover, where that is possible.
pub(crate) const POLL: Duration = Duration::from_millis(30);

#[derive(Default)]
pub(crate) struct FileDrag {
    hovering: Vec<PathBuf>,
    dropped: Vec<PathBuf>,
    /// Where the hover was last reported, `None` if it has not been.
    at: Option<Point>,
}

impl FileDrag {
    pub(crate) fn hover(&mut self, path: PathBuf) {
        self.hovering.push(path);
        self.at = None;
    }

    pub(crate) fn drop_file(&mut self, path: PathBuf) {
        self.dropped.push(path);
    }

    pub(crate) fn cancel(&mut self, tree: &mut UiTree) {
        *self = Self::default();
        tree.dispatch_event(&Event::DragLeave);
    }

    /// Delivers what arrived. `last` is where the pointer was last reported, used
    /// where it cannot be asked for. Returns when to look again, if files still hover.
    pub(crate) fn flush(
        &mut self,
        tree: &mut UiTree,
        window: &Window,
        last: Point,
    ) -> Option<Duration> {
        if self.hovering.is_empty() && self.dropped.is_empty() {
            return None;
        }
        #[cfg(windows)]
        let pos = crate::win32::cursor_position(window).map_or(last, |p| {
            crate::input::logical_point(p, window.scale_factor())
        });
        #[cfg(not(windows))]
        let pos = last;
        if !self.dropped.is_empty() {
            let paths = std::mem::take(&mut self.dropped).into();
            *self = Self::default();
            tree.dispatch_event(&Event::FilesDropped { pos, paths });
        } else if self.at.replace(pos) != Some(pos) {
            let paths = self.hovering.as_slice().into();
            tree.dispatch_event(&Event::FilesHovered { pos, paths });
        }
        if tree.needs_redraw() {
            window.request_redraw();
        }
        (cfg!(windows) && !self.hovering.is_empty()).then_some(POLL)
    }
}
