//! An area that takes files dragged in from other applications: [`drop_zone`].

use sagui_core::event::{DragDropEffects, DropInfo, Event, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::held::BoxFn;
use sagui_core::id::NodeId;
use sagui_core::render::PaintCx;
use sagui_core::system::PickedFile;
use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, ViewExt, Widget};
use smallvec::smallvec;

#[cfg(target_arch = "wasm32")]
mod page;

type OnFiles = BoxFn<dyn FnMut(Vec<PickedFile>, DropInfo)>;

/// An area that files can be dropped on. Made by [`drop_zone`].
///
/// ```
/// use sagui_widgets::{drop_zone, label};
///
/// let target = drop_zone(label("Drop pictures here"))
///     .accept_extensions(["png", "jpg"])
///     .on_files(|files, _| {
///         for file in files {
///             println!("{}: {:?} bytes", file.name(), file.size());
///         }
///     });
/// ```
pub struct DropZone {
    modifiers: sagui_core::tree::Modifiers,
    child: sagui_core::tree::AnyView,
    on_files: Option<OnFiles>,
    extensions: Vec<String>,
}

/// Wraps `child` so that files can be dropped on it. The whole area counts, gaps
/// included, and is outlined while files it would take are over it.
///
/// Dropping files needs a pointer and another application: give the same action a
/// button too, one that calls [`pick_files`](sagui_core::system::pick_files), which
/// gives the same kind of file. Works on the desktop and in a browser.
///
/// Values dragged inside the window are taken with
/// [`ViewExt::on_drop`], which works on this view like on any other. See
/// `crates/sagui/docs/drag-and-drop.md` for what each platform reports.
#[cfg_attr(all(feature = "inspect", debug_assertions), track_caller)]
pub fn drop_zone<C: View>(child: C) -> DropZone {
    DropZone {
        modifiers: Default::default(),
        child: child.into_child(),
        on_files: None,
        extensions: Vec::new(),
    }
}

impl DropZone {
    /// Runs once for each drop, with all the files that were accepted. Read one with
    /// [`PickedFile::read`]; on a desktop it also has a [`path`](PickedFile::path). A
    /// browser gives no path, and reads the files into memory before this runs.
    #[inline(never)]
    pub fn on_files(mut self, f: impl FnMut(Vec<PickedFile>, DropInfo) + 'static) -> Self {
        self.on_files = Some(BoxFn::new(Box::new(f)));
        self
    }

    /// Takes only files whose names end in one of these, ignoring case: `"png"`,
    /// `".tar.gz"`. Other files of a mixed drop are left out, and a drop with none
    /// that fits passes through to whatever is behind.
    #[inline(never)]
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
    fn takes(&self, file: &PickedFile) -> bool {
        if self.extensions.is_empty() {
            return true;
        }
        let name = file.name().to_lowercase();
        self.extensions.iter().any(|e| name.ends_with(e.as_str()))
    }

    /// The same for a file that hovers.
    fn would_take(&self, file: &PickedFile) -> bool {
        #[cfg(target_arch = "wasm32")]
        return page::would_take(&self.extensions, file.mime());
        #[cfg(not(target_arch = "wasm32"))]
        self.takes(file)
    }
}

impl DropZone {
    common_modifiers!();
    common_height!();
    common_width!();
    common_size!();
}
impl View for DropZone {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.use_file_drop();
        #[cfg(target_arch = "wasm32")]
        page::listen();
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
        self.modifiers.apply(tree, id)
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
        cx.measure_wrapped(children, constraints)
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        cx.arrange_child(children[0], bounds);
    }

    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}

    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, bounds: Rect, _: NodeFlags) -> Propagation {
        match event {
            Event::FilesHovered { files, .. }
                if self.on_files.is_some() && files.iter().any(|f| self.would_take(f)) =>
            {
                Propagation::Stop
            }
            Event::FilesDropped { pos, files }
                if self.on_files.is_some() && files.iter().any(|f| self.takes(f)) =>
            {
                let files = files.iter().filter(|f| self.takes(f)).cloned().collect();
                let info = DropInfo::new(
                    Point::new(pos.x - bounds.x0, pos.y - bounds.y0),
                    DragDropEffects::COPY,
                );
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
