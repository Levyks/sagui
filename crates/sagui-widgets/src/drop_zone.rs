//! An area that takes files dragged in from other applications: [`drop_zone`].

use sagui_core::event::{DragDropEffects, DropInfo, Event, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::NodeId;
use sagui_core::render::PaintCx;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, ViewExt, Widget};
use smallvec::smallvec;
use std::path::PathBuf;
use std::rc::Rc;

type OnFiles = Box<dyn FnMut(Vec<PathBuf>, DropInfo)>;

/// An area that files can be dropped on. Made by [`drop_zone`].
///
/// ```
/// use sagui_widgets::{drop_zone, label};
///
/// let target = drop_zone(label("Drop pictures here"))
///     .accept_extensions(["png", "jpg"])
///     .on_files(|paths, _| println!("{} files", paths.len()));
/// ```
pub struct DropZone<C> {
    modifiers: sagui_core::tree::Modifiers,
    child: C,
    on_files: Option<OnFiles>,
    extensions: Vec<String>,
}

/// Wraps `child` so that files can be dropped on it. The whole area counts, gaps
/// included, and is outlined while files it would take are over it.
///
/// Dropping files needs a pointer and another application: give the same action a
/// button too, for example one that opens a file dialog.
///
/// Values dragged inside the window are taken with
/// [`ViewExt::on_drop`], which works on this view like on any other. See
/// `crates/sagui/docs/drag-and-drop.md` for what each platform reports.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn drop_zone<C: View>(child: C) -> DropZone<C> {
    DropZone {
        modifiers: Default::default(),
        child,
        on_files: None,
        extensions: Vec::new(),
    }
}

impl<C> DropZone<C> {
    /// Runs once for each drop, with all the files that were accepted.
    pub fn on_files(mut self, f: impl FnMut(Vec<PathBuf>, DropInfo) + 'static) -> Self {
        self.on_files = Some(Box::new(f));
        self
    }

    /// Takes only files whose names end in one of these, ignoring case: `"png"`,
    /// `".tar.gz"`. Other files of a mixed drop are left out, and a drop with none
    /// that fits passes through to whatever is behind.
    pub fn accept_extensions<S: AsRef<str>>(
        mut self,
        extensions: impl IntoIterator<Item = S>,
    ) -> Self {
        self.extensions = extensions
            .into_iter()
            .map(|e| format!(".{}", e.as_ref().trim_start_matches('.').to_lowercase()))
            .collect();
        self
    }
}

struct DropZoneWidget {
    on_files: Option<OnFiles>,
    extensions: Vec<String>,
}

impl DropZoneWidget {
    fn takes(&self, path: &std::path::Path) -> bool {
        if self.extensions.is_empty() {
            return true;
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        self.extensions.iter().any(|e| name.ends_with(e.as_str()))
    }

    fn any(&self, paths: &Rc<[PathBuf]>) -> bool {
        self.on_files.is_some() && paths.iter().any(|p| self.takes(p))
    }
}

impl<C: View> DropZone<C> {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl<C: View> View for DropZone<C> {
    fn build(mut self, tree: &mut UiTree) -> NodeId {
        let modifiers = std::mem::take(&mut self.modifiers);
        // First, so that the app's own `drop_highlight(false)` wins.
        let child = self.child.build(tree);
        let id = Built(
            DropZoneWidget {
                on_files: self.on_files,
                extensions: self.extensions,
            },
            child,
        )
        .drop_highlight(true)
        .build(tree);
        modifiers.apply(tree, id)
    }
}

struct Built(DropZoneWidget, NodeId);

impl View for Built {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(self.0, smallvec![self.1])
    }
}

impl Widget for DropZoneWidget {
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        cx.measure_child(children[0], constraints)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        cx.arrange_child(children[0], bounds);
    }

    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}

    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, bounds: Rect, _: NodeFlags) -> Propagation {
        match event {
            Event::FilesHovered { paths, .. } if self.any(paths) => Propagation::Stop,
            Event::FilesDropped { pos, paths } if self.any(paths) => {
                let files = paths.iter().filter(|p| self.takes(p)).cloned().collect();
                let info = DropInfo {
                    position: Point::new(pos.x - bounds.x0, pos.y - bounds.y0),
                    effect: DragDropEffects::COPY,
                };
                if let Some(on_files) = &mut self.on_files {
                    on_files(files, info);
                }
                cx.request_paint();
                Propagation::Stop
            }
            _ => Propagation::Continue,
        }
    }
}
