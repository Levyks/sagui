//! Renders real sagui widgets to PNG (light theme) — marketing asset.
use sagui::prelude::*;
use sagui_core::render::{RenderList, Renderer};
use sagui_core::tree::UiTree;
use sagui_sw::SoftwareRenderer;

fn main() {
    let out = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "widgets_preview.png".into());
    let mut renderer = SoftwareRenderer::default();
    let mut tree = UiTree::new();
    tree.set_text_measurer(renderer.text_measurer());

    let check1 = RwSignal::new(true);
    let check2 = RwSignal::new(false);
    let tog = RwSignal::new(true);
    let radio = RwSignal::new(1);
    let sl = RwSignal::new(0.65_f64);
    let num = RwSignal::new(42.0_f64);
    let date = RwSignal::new(SimpleDate::new(2026, 12, 3));

    let buttons_col = vstack((
        label("Buttons & selection").font_size(14.0).bold(),
        hstack((
            button("Primary"),
            button("Default"),
            toggle_button("Toggle", tog),
        ))
        .spacing(8.0),
        checkbox("Enable notifications", check1),
        checkbox("Auto-update on startup", check2),
        hstack((
            radio_button("Option A", 1, radio),
            radio_button("Option B", 2, radio),
        ))
        .spacing(10.0),
    ))
    .spacing(10.0);

    let input_col = vstack((
        label("Input & progress").font_size(14.0).bold(),
        numeric_up_down(num),
        date_picker(date),
        slider(sl, 0.0, 1.0),
        progress_bar(65.0),
        hstack((progress_ring(), progress_ring())).spacing(12.0),
    ))
    .spacing(10.0);

    let root = hstack((buttons_col, input_col))
        .spacing(36.0)
        .padding(32.0)
        .build(&mut tree);

    tree.set_root(root);
    tree.set_dpi_scale(1.25);
    tree.layout(Size::new(720.0, 245.0));

    let mut list = RenderList::new();
    tree.paint(&mut list);
    renderer.begin_frame(900, 306, 1.25, Color::from_hex(0xFFFFFF));
    renderer.replay(&list);
    renderer.end_frame();
    renderer.pixmap().save_png(&out).expect("save png");
    println!("Saved {out}");
}
