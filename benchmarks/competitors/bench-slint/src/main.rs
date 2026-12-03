#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use slint::{ModelRc, SharedString, VecModel};
use std::rc::Rc;
use std::time::Instant;

slint::slint! {
    import { Button, CheckBox, LineEdit, ListView, ProgressIndicator, Slider, Switch, VerticalBox, HorizontalBox } from "std-widgets.slint";

    export component BenchWindow inherits Window {
        title: "slint — Benchmark";
        width: 780px;
        height: 560px;
        in property <[string]> rows;
        in-out property <float> progress: 68;
        in-out property <string> input-text: "Benchmarking Rust GUI frameworks";

        VerticalBox {
            HorizontalBox {
                Text { text: "Framework Benchmark"; font-size: 18px; vertical-alignment: center; }
                Button { text: "Primary Action"; }
                Button { text: "Secondary"; }
                CheckBox { text: "Enable cache"; checked: true; }
                Switch { text: "Dark accent"; checked: true; }
            }
            HorizontalBox {
                VerticalBox {
                    Text { text: "Form Controls"; font-size: 14px; }
                    LineEdit { text <=> root.input-text; width: 260px; }
                    Slider { value <=> root.progress; minimum: 0; maximum: 100; width: 260px; }
                    ProgressIndicator { progress: root.progress / 100; width: 260px; height: 10px; }
                    HorizontalBox {
                        Button { text: "Save"; }
                        Button { text: "Cancel"; }
                        Button { text: "Reset"; }
                    }
                    Text { text: "Status & Metrics"; font-size: 14px; }
                    Text { text: "Comparing startup, binary size, and RAM."; }
                    Text { text: "780x560 window with 2,000-item virtualized list."; }
                }
                VerticalBox {
                    Text { text: "Virtualized ListView (2,000 rows)"; font-size: 14px; }
                    ListView {
                        width: 360px;
                        height: 380px;
                        for row in root.rows : Text {
                            text: row;
                            height: 22px;
                        }
                    }
                }
            }
        }
    }
}

fn main() -> Result<(), slint::PlatformError> {
    let start = Instant::now();
    let win = BenchWindow::new()?;
    let rows: Vec<SharedString> = (0..2_000)
        .map(|i| SharedString::from(format!("Virtualized Benchmark Row #{i:04}")))
        .collect();
    win.set_rows(ModelRc::new(VecModel::from(rows)));

    let logged = Rc::new(std::cell::Cell::new(false));
    let logged_c = logged.clone();
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::SingleShot,
        std::time::Duration::from_millis(1),
        move || {
            if !logged_c.replace(true) {
                if let Ok(path) = std::env::var("BENCH_OUT") {
                    let ms = start.elapsed().as_secs_f64() * 1000.0;
                    let _ = std::fs::write(path, format!("first_frame_ms={ms:.2}\n"));
                }
            }
        },
    );

    win.run()
}
