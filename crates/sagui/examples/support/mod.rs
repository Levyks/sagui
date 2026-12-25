//! Shared offscreen mode for the interactive reference examples.
use sagui::prelude::*;
use sagui_core::{
    render::{Frame, FrameRenderer, RenderList},
    tree::UiTree,
};
use sagui_sw::SoftwareRenderer;

pub fn capture_if_requested<V: View>(width: f64, height: f64, build: impl FnOnce() -> V) -> bool {
    let args: Vec<_> = std::env::args().collect();
    if args.get(1).map(String::as_str) != Some("--snapshot") {
        return false;
    }
    let output = args.get(2).expect("--snapshot expects a PNG path");
    let scale = args
        .windows(2)
        .find_map(|a| (a[0] == "--scale").then(|| a[1].parse::<f64>().expect("invalid scale")))
        .unwrap_or(1.25);
    let mut tree = UiTree::new();
    tree.set_dpi_scale(scale);
    // Pages that load ask for one. A picture is taken before any answer.
    tree.set_dispatcher(sagui_core::platform::UiDispatcher::new(|_| {}));
    if args.iter().any(|a| a == "--dark") {
        tree.set_theme(Theme::sagui().dark());
    }
    let render = |renderer: &mut dyn FrameRenderer,
                  measurer: Box<dyn sagui_core::render::TextMeasurer>| {
        tree.set_text_measurer(measurer);
        let root = tree.mount(|tree| build().build(tree));
        tree.set_root(root);
        tree.layout(Size::new(width, height));
        // `--tabs N` shows the focus where N presses of Tab leave it.
        let tabs = args
            .windows(2)
            .find_map(|a| (a[0] == "--tabs").then(|| a[1].parse().expect("invalid tab count")));
        for _ in 0..tabs.unwrap_or(0) {
            tree.dispatch_event(&sagui_core::event::Event::KeyDown {
                key: Key::Tab,
                modifiers: Modifiers::empty(),
            });
        }
        tree.layout(Size::new(width, height));
        let mut list = RenderList::new();
        tree.paint(&mut list);
        renderer
            .render(Frame {
                width: (width * scale).round() as u32,
                height: (height * scale).round() as u32,
                scale,
                clear: tree.theme().colors.window,
                damage: None,
                list: &list,
            })
            .expect("render offscreen example");
    };
    if args.iter().any(|a| a == "--gdi") {
        #[cfg(all(windows, feature = "gdi"))]
        {
            let mut renderer = sagui_gdi::GdiRenderer::new();
            let m = renderer.text_measurer();
            render(&mut renderer, Box::new(m));
            let mut rgba = renderer.pixels_bgra().to_vec();
            for p in rgba.as_chunks_mut::<4>().0 {
                p.swap(0, 2);
                p[3] = 255;
            }
            let size = sagui_sw::tiny_skia::IntSize::from_wh(
                (width * scale).round() as u32,
                (height * scale).round() as u32,
            )
            .unwrap();
            sagui_sw::tiny_skia::Pixmap::from_vec(rgba, size)
                .unwrap()
                .save_png(output)
                .unwrap();
            return true;
        }
        #[cfg(not(all(windows, feature = "gdi")))]
        panic!("--gdi requires Windows and the gdi feature");
    }
    let mut renderer = SoftwareRenderer::default();
    let m = renderer.text_measurer();
    render(&mut renderer, Box::new(m));
    renderer.pixmap().save_png(output).expect("save snapshot");
    true
}
