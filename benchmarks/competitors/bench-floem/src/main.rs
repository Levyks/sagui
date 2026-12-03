#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use floem::prelude::*;
use std::time::Instant;

fn main() {
    let start = Instant::now();
    let items = RwSignal::new(im::Vector::from_iter(
        (0..2_000).map(|i| format!("Virtualized Benchmark Row #{i:04}")),
    ));
    let checked = RwSignal::new(true);
    let toggled = RwSignal::new(true);
    let text = RwSignal::new("Benchmarking Rust GUI frameworks".to_owned());

    let view = v_stack((
        h_stack((
            label(|| "Framework Benchmark").style(|s| s.font_size(18.0)),
            button("Primary Action"),
            button("Secondary"),
            checkbox(move || checked.get()).on_update(move |v| checked.set(v)),
            toggle_button(move || toggled.get()).on_toggle(move |v| toggled.set(v)),
        ))
        .style(|s| s.gap(12.0).items_center()),
        h_stack((
            v_stack((
                label(|| "Form Controls").style(|s| s.font_size(14.0)),
                text_input(text).style(|s| s.width(260.0)),
                h_stack((button("Save"), button("Cancel"), button("Reset")))
                    .style(|s| s.gap(8.0)),
                label(|| "Status & Metrics").style(|s| s.font_size(14.0)),
                label(|| "Comparing startup, binary size, and RAM."),
                label(|| "780x560 window with 2,000-item virtualized list."),
            ))
            .style(|s| s.gap(10.0)),
            v_stack((
                label(|| "Virtualized List (2,000 rows)").style(|s| s.font_size(14.0)),
                scroll(
                    virtual_stack(
                        VirtualDirection::Vertical,
                        VirtualItemSize::Fixed(Box::new(|| 22.0)),
                        move || items.get(),
                        |row: &String| row.clone(),
                        |row| label(move || row.clone()).style(|s| s.height(22.0)),
                    )
                    .style(|s| s.flex_col()),
                )
                .style(|s| s.width(360.0).height(380.0)),
            ))
            .style(|s| s.gap(8.0)),
        ))
        .style(|s| s.gap(14.0)),
    ))
    .style(|s| s.padding(14.0).gap(14.0));

    if let Ok(path) = std::env::var("BENCH_OUT") {
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        let _ = std::fs::write(path, format!("first_frame_ms={ms:.2}\n"));
    }

    floem::launch(move || view);
}
