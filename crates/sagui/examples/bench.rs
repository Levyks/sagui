//! Frame-time & sustained-FPS benchmark comparing `gdi`, `sw`, and `wgpu` on the same UI scene.
//!
//! Run with:
//! `cargo run --release -p sagui --features gdi,wgpu --example bench`

use sagui::prelude::*;
use sagui_core::render::RenderList;
use sagui_core::tree::UiTree;
use std::time::Instant;

fn build_bench_scene() -> impl View {
    let items = RwSignal::new(
        (0..2_000)
            .map(|i| format!("Virtualized Benchmark Row #{i:04}"))
            .collect::<Vec<_>>(),
    );
    let selected = RwSignal::new(Some("Virtualized Benchmark Row #0003".to_owned()));
    let checked = RwSignal::new(true);
    let toggled = RwSignal::new(true);
    let progress = RwSignal::new(68.0);
    let text = RwSignal::new("Benchmarking sagui render backends".to_owned());

    dock_panel((
        hstack((
            label("sagui Render Benchmark").font_size(18.0),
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
                        label("Per-node RenderList caching + dirty-region clipping active.")
                            .muted(),
                        label("Measuring layout + paint + rasterization at 975x700 (1.25x DPI).")
                            .muted(),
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

fn summarize(name: &str, samples_us: &mut [f64]) {
    samples_us.sort_by(|a, b| a.total_cmp(b));
    let avg_us = samples_us.iter().sum::<f64>() / samples_us.len() as f64;
    let p50_us = samples_us[samples_us.len() / 2];
    let p95_us = samples_us[(samples_us.len() * 95) / 100];
    let avg_ms = avg_us / 1000.0;
    let p95_ms = p95_us / 1000.0;
    let fps = 1000.0 / avg_ms;
    println!(
        "{name:<22} | avg: {avg_ms:6.3} ms | p50: {:6.3} ms | p95: {p95_ms:6.3} ms | ~{fps:7.1} FPS",
        p50_us / 1000.0
    );
}

fn main() {
    const LOGICAL_W: f64 = 780.0;
    const LOGICAL_H: f64 = 560.0;
    const SCALE: f64 = 1.25;
    const PHYS_W: u32 = 975;
    const PHYS_H: u32 = 700;
    const ITERS: usize = 200;

    let mut tree = UiTree::new();
    let root = build_bench_scene().build(&mut tree);
    tree.set_root(root);
    tree.set_dpi_scale(SCALE);
    tree.layout(Size::new(LOGICAL_W, LOGICAL_H));
    let mut list = RenderList::new();
    tree.paint(&mut list);
    #[cfg_attr(
        not(any(feature = "sw", feature = "gdi", feature = "wgpu")),
        allow(unused)
    )]
    let clear = tree.theme().colors.window;
    #[cfg_attr(
        not(any(feature = "sw", feature = "gdi", feature = "wgpu")),
        allow(unused)
    )]
    let dirty_btn = Rect::new(220.0, 12.0, 340.0, 48.0);

    let stats = list.stats();
    println!(
        "sagui Render Benchmark — {PHYS_W}x{PHYS_H} ({SCALE}x DPI), {} commands ({} fills, {} strokes, {} texts, {} circles, {} clips), {ITERS} frames/test\n",
        list.len(),
        stats.fill_rects,
        stats.stroke_rects,
        stats.texts,
        stats.circles,
        stats.clips
    );

    // 1. Retained paint cache check (0 dirty nodes -> pure cache replay)
    let mut cache_samples = Vec::with_capacity(ITERS);
    for _ in 0..ITERS {
        let t0 = Instant::now();
        tree.paint(&mut list);
        cache_samples.push(t0.elapsed().as_secs_f64() * 1e6);
    }
    summarize("tree.paint (cached)", &mut cache_samples);

    // 2. Software backend (tiny-skia + swash)
    #[cfg(feature = "sw")]
    {
        use sagui_core::render::Renderer;
        let mut sw = sagui_sw::SoftwareRenderer::default();
        // Warmup glyph cache
        sw.begin_frame(PHYS_W, PHYS_H, SCALE, clear);
        sw.replay(&list);
        sw.end_frame();

        let mut full = Vec::with_capacity(ITERS);
        for _ in 0..ITERS {
            let t0 = Instant::now();
            sw.begin_frame(PHYS_W, PHYS_H, SCALE, clear);
            sw.replay(&list);
            sw.end_frame();
            full.push(t0.elapsed().as_secs_f64() * 1e6);
        }
        summarize("sw  (full frame)", &mut full);

        let mut dirty = Vec::with_capacity(ITERS);
        for _ in 0..ITERS {
            let t0 = Instant::now();
            sw.begin_frame_dirty(PHYS_W, PHYS_H, SCALE, clear, Some(dirty_btn.into()));
            sw.replay(&list);
            sw.end_frame();
            dirty.push(t0.elapsed().as_secs_f64() * 1e6);
        }
        summarize("sw  (dirty 120x36)", &mut dirty);
    }

    // 3. Native Win32 GDI/GDI+ backend (tiny-gdi + ClearType)
    #[cfg(all(feature = "gdi", windows))]
    {
        use sagui_core::render::Renderer;
        let mut gdi = sagui_gdi::GdiRenderer::new();
        // Warmup
        gdi.begin_frame(PHYS_W, PHYS_H, SCALE, clear);
        gdi.replay(&list);
        gdi.end_frame();

        let mut full = Vec::with_capacity(ITERS);
        for _ in 0..ITERS {
            let t0 = Instant::now();
            gdi.begin_frame(PHYS_W, PHYS_H, SCALE, clear);
            gdi.replay(&list);
            gdi.end_frame();
            full.push(t0.elapsed().as_secs_f64() * 1e6);
        }
        summarize("gdi (full frame)", &mut full);

        let mut dirty = Vec::with_capacity(ITERS);
        for _ in 0..ITERS {
            let t0 = Instant::now();
            gdi.begin_frame_dirty(PHYS_W, PHYS_H, SCALE, clear, Some(dirty_btn.into()));
            gdi.replay(&list);
            gdi.end_frame();
            dirty.push(t0.elapsed().as_secs_f64() * 1e6);
        }
        summarize("gdi (dirty 120x36)", &mut dirty);
    }

    // 4. GPU backend (wgpu DX12/Vulkan + swash atlas)
    #[cfg(feature = "wgpu")]
    {
        match sagui_wgpu::WgpuRenderer::new_headless(PHYS_W, PHYS_H) {
            Ok(mut gpu) => {
                // Warmup glyph atlas & pipeline
                gpu.render_and_present(PHYS_W, PHYS_H, SCALE, clear, &list)
                    .expect("render benchmark frame");

                let mut full = Vec::with_capacity(ITERS);
                for _ in 0..ITERS {
                    let t0 = Instant::now();
                    gpu.render_and_present(PHYS_W, PHYS_H, SCALE, clear, &list)
                        .expect("render benchmark frame");
                    full.push(t0.elapsed().as_secs_f64() * 1e6);
                }
                summarize("wgpu (full frame)", &mut full);
            }
            Err(e) => eprintln!("wgpu benchmark skipped: {e}"),
        }
    }
}
