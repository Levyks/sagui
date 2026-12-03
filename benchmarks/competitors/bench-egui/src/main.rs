#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use std::time::Instant;

struct BenchApp {
    start: Instant,
    first_frame_logged: bool,
    items: Vec<String>,
    selected: usize,
    checked: bool,
    toggled: bool,
    progress: f32,
    text: String,
}

impl Default for BenchApp {
    fn default() -> Self {
        Self {
            start: Instant::now(),
            first_frame_logged: false,
            items: (0..2_000)
                .map(|i| format!("Virtualized Benchmark Row #{i:04}"))
                .collect(),
            selected: 3,
            checked: true,
            toggled: true,
            progress: 68.0,
            text: "Benchmarking Rust GUI frameworks".to_owned(),
        }
    }
}

impl eframe::App for BenchApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show_inside(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Framework Benchmark");
                let _ = ui.button("Primary Action");
                let _ = ui.button("Secondary");
                ui.checkbox(&mut self.checked, "Enable cache");
                ui.checkbox(&mut self.toggled, "Dark accent");
            });
            ui.separator();
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.group(|ui| {
                        ui.label("Form Controls");
                        ui.text_edit_singleline(&mut self.text);
                        ui.add(egui::Slider::new(&mut self.progress, 0.0..=100.0));
                        ui.add(egui::ProgressBar::new(self.progress / 100.0));
                        ui.horizontal(|ui| {
                            let _ = ui.button("Save");
                            let _ = ui.button("Cancel");
                            let _ = ui.button("Reset");
                        });
                    });
                    ui.group(|ui| {
                        ui.label("Status & Metrics");
                        ui.label("Comparing startup, binary size, and RAM.");
                        ui.label("780x560 window with 2,000-item virtualized list.");
                    });
                });
                ui.group(|ui| {
                    ui.vertical(|ui| {
                        ui.label("Virtualized ListBox (2,000 rows)");
                        egui::ScrollArea::vertical().max_height(380.0).show_rows(
                            ui,
                            20.0,
                            self.items.len(),
                            |ui, range| {
                                for i in range {
                                    if ui
                                        .selectable_label(self.selected == i, &self.items[i])
                                        .clicked()
                                    {
                                        self.selected = i;
                                    }
                                }
                            },
                        );
                    });
                });
            });
        });

        if !self.first_frame_logged {
            self.first_frame_logged = true;
            if let Ok(path) = std::env::var("BENCH_OUT") {
                let ms = self.start.elapsed().as_secs_f64() * 1000.0;
                let _ = std::fs::write(path, format!("first_frame_ms={ms:.2}\n"));
            }
        }
    }
}

fn main() -> eframe::Result {
    let start = Instant::now();
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([780.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(
        "egui — Benchmark",
        opts,
        Box::new(move |_cc| {
            let mut app = BenchApp::default();
            app.start = start;
            Ok(Box::new(app))
        }),
    )
}
