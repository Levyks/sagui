use sagui::prelude::*;
use sagui_core::render::{RenderList, Renderer};
use sagui_core::tree::UiTree;
use sagui_sw::SoftwareRenderer;

fn main() {
    let out_path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "counter_preview.png".to_owned());

    let mut renderer = SoftwareRenderer::default();
    let mut tree = UiTree::new();
    tree.set_text_measurer(renderer.text_measurer());

    let count = RwSignal::new(3);
    let root = vstack((
        label("Hello, sagui!").font_size(24.0),
        label(move || format!("Count: {}", count.get())).font_size(20.0),
        hstack((
            button("Increment"),
            button("Decrement"),
            button("Reset"),
        ))
        .spacing(10.0),
        button("Exit"),
    ))
    .spacing(16.0)
    .padding(24.0)
    .build(&mut tree);

    tree.set_root(root);
    tree.set_dpi_scale(1.25);
    tree.layout(Size::new(420.0, 260.0));

    let mut list = RenderList::new();
    tree.paint(&mut list);

    renderer.begin_frame(525, 325, 1.25, Color::from_hex(0xF8FAFC));
    renderer.replay(&list);
    renderer.end_frame();

    renderer
        .pixmap()
        .save_png(&out_path)
        .expect("save counter preview png");
    println!("Saved {out_path}");
}
