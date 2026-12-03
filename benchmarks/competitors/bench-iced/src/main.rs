#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use iced::widget::{
    button, checkbox, column, container, progress_bar, row, scrollable, slider, text, text_input,
    toggler,
};
use iced::{Element, Length, Size};
use std::cell::Cell;
use std::time::Instant;

struct BenchApp {
    start: Instant,
    logged: Cell<bool>,
    items: Vec<String>,
    checked: bool,
    toggled: bool,
    progress: f32,
    input: String,
}

#[derive(Debug, Clone)]
enum Msg {
    Noop,
    ToggleCheck(bool),
    ToggleSwitch(bool),
    Slide(f32),
    Input(String),
}

impl BenchApp {
    fn new(start: Instant) -> Self {
        Self {
            start,
            logged: Cell::new(false),
            items: (0..2_000)
                .map(|i| format!("Virtualized Benchmark Row #{i:04}"))
                .collect(),
            checked: true,
            toggled: true,
            progress: 68.0,
            input: "Benchmarking Rust GUI frameworks".to_owned(),
        }
    }

    fn update(&mut self, msg: Msg) {
        match msg {
            Msg::Noop => {}
            Msg::ToggleCheck(v) => self.checked = v,
            Msg::ToggleSwitch(v) => self.toggled = v,
            Msg::Slide(v) => self.progress = v,
            Msg::Input(s) => self.input = s,
        }
    }

    fn view(&self) -> Element<'_, Msg> {
        if !self.logged.replace(true) {
            if let Ok(path) = std::env::var("BENCH_OUT") {
                let ms = self.start.elapsed().as_secs_f64() * 1000.0;
                let _ = std::fs::write(path, format!("first_frame_ms={ms:.2}\n"));
            }
        }

        let top = row![
            text("Framework Benchmark").size(18),
            button("Primary Action").on_press(Msg::Noop),
            button("Secondary").on_press(Msg::Noop),
            checkbox(self.checked)
                .label("Enable cache")
                .on_toggle(Msg::ToggleCheck),
            toggler(self.toggled)
                .label("Dark accent")
                .on_toggle(Msg::ToggleSwitch),
        ]
        .spacing(12);

        let form = column![
            text("Form Controls").size(14),
            text_input("Type...", &self.input)
                .on_input(Msg::Input)
                .width(260),
            slider(0.0..=100.0, self.progress, Msg::Slide).width(260),
            progress_bar(0.0..=100.0, self.progress).length(260),
            row![
                button("Save").on_press(Msg::Noop),
                button("Cancel").on_press(Msg::Noop),
                button("Reset").on_press(Msg::Noop),
            ]
            .spacing(8),
            text("Status & Metrics").size(14),
            text("Comparing startup, binary size, and RAM."),
            text("780x560 window with 2,000-item list."),
        ]
        .spacing(10);

        let list_col = column(self.items.iter().take(200).map(|s| text(s).into())).spacing(4);
        let list_panel = column![
            text("ListBox (scrollable)").size(14),
            scrollable(list_col).height(380).width(360),
        ]
        .spacing(8);

        container(column![top, row![form, list_panel].spacing(16)].spacing(14))
            .padding(14)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }
}

fn main() -> iced::Result {
    let start = Instant::now();
    iced::application(move || BenchApp::new(start), BenchApp::update, BenchApp::view)
        .title("iced — Benchmark")
        .window_size(Size::new(780.0, 560.0))
        .run()
}
