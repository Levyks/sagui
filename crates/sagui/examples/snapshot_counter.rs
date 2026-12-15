//! Marketing render: the counter app from the snippet, offscreen.
use sagui::prelude::*;
use sagui_core::render::{RenderList, Renderer};
use sagui_core::tree::UiTree;
use sagui_sw::SoftwareRenderer;

fn main() {
    let out = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "counter_render.png".into());
    let mut renderer = SoftwareRenderer::default();
    let mut tree = UiTree::new();
    tree.set_text_measurer(renderer.text_measurer());

    let count = RwSignal::new(0_i32);

    let root = vstack((
        label("Counter").font_size(26.0).bold(),
        label(move || format!("Count: {}", count.get())).font_size(20.0),
        hstack((
            button("+ Increment").on_click(move |_| count.update(|n| *n += 1)),
            button("Reset").on_click(move |_| count.set(0)),
        ))
        .spacing(10.0),
    ))
    .spacing(16.0)
    .padding(28.0)
    .build(&mut tree);

    tree.set_root(root);
    tree.set_dpi_scale(1.25);
    tree.layout(Size::new(360.0, 160.0));

    let mut list = RenderList::new();
    tree.paint(&mut list);
    renderer.begin_frame(450, 200, 1.25, Color::from_hex(0xFFFFFF));
    renderer.replay(&list);
    renderer.end_frame();
    renderer.pixmap().save_png(&out).expect("save png");
    println!("Saved {out}");
}
