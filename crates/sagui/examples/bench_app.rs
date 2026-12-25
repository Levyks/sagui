#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use sagui::prelude::*;

fn build_bench_app() -> impl View {
    let items = RwSignal::new(
        (0..2_000)
            .map(|i| format!("Virtualized Benchmark Row #{i:04}"))
            .collect::<Vec<_>>(),
    );
    let selected = RwSignal::new(Some("Virtualized Benchmark Row #0003".to_owned()));
    let checked = RwSignal::new(true);
    let toggled = RwSignal::new(true);
    let progress = RwSignal::new(68.0);
    let text = RwSignal::new("Benchmarking sagui vs MewUI".to_owned());

    dock_panel((
        hstack((
            label("Framework Benchmark").font_size(18.0),
            button("Primary Action"),
            button("Secondary"),
            checkbox("Enable cache", checked),
            toggle_switch("Dark accent", toggled),
        ))
        .spacing(12.0)
        .align(Alignment::Center)
        .padding(Insets::uniform(12.0))
        .dock_top(),
        hstack((
            vstack((
                card(
                    vstack((
                        label("Form Controls").font_size(14.0),
                        text_box(text).width(260.0),
                        slider(progress, 0.0, 100.0).width(260.0),
                        progress_bar(progress).width(260.0),
                        hstack((button("Save"), button("Cancel"), button("Reset"))).spacing(8.0),
                    ))
                    .spacing(10.0),
                ),
                card(
                    vstack((
                        label("Status & Metrics").font_size(14.0),
                        label("Comparing startup, binary size, RAM, CPU, and FPS.").muted(),
                        label("780x560 window with 2,000-item virtualized list.").muted(),
                    ))
                    .spacing(6.0),
                ),
            ))
            .spacing(12.0),
            card(
                vstack((
                    label("Virtualized list (2,000 rows)").font_size(14.0),
                    list(items, String::clone)
                        .label(|row| row)
                        .accessible_label("Items")
                        .selected(selected)
                        .size(360.0, 380.0),
                ))
                .spacing(8.0),
            ),
        ))
        .spacing(14.0)
        .padding(Insets::uniform(14.0)),
    ))
}

fn main() {
    // One binary = one backend: benchmark rows are built with exactly one
    // backend feature enabled, so the default backend IS the measured one.
    // No runtime switching — what you ship is what you measure.
    App::new()
        .benchmark_mode()
        .title("sagui — Benchmark")
        .size(780.0, 560.0)
        .run(build_bench_app);
}
