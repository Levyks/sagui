//! Shared offscreen mode for the interactive reference examples.
use sagui::prelude::*;
use sagui_core::{
    render::{RenderList, Renderer},
    tree::UiTree,
};
use sagui_sw::SoftwareRenderer;

pub fn capture_if_requested<V: View>(width: f64, height: f64, build: impl FnOnce() -> V) -> bool {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new("--snapshot")) {
        return false;
    }
    let output = args.next().expect("--snapshot expects a PNG path");
    let mut renderer = SoftwareRenderer::default();
    let mut tree = UiTree::new();
    tree.set_text_measurer(renderer.text_measurer());
    tree.set_dpi_scale(1.25);
    if args.any(|arg| arg == "--dark") {
        tree.set_theme(Theme::DARK);
    }
    let root = build().build(&mut tree);
    tree.set_root(root);
    tree.layout(Size::new(width, height));
    let mut list = RenderList::new();
    tree.paint(&mut list);
    renderer.begin_frame(
        (width * 1.25).round() as u32,
        (height * 1.25).round() as u32,
        1.25,
        tree.theme().window_bg,
    );
    renderer.replay(&list);
    renderer.end_frame();
    renderer.pixmap().save_png(output).expect("save snapshot");
    true
}
