use sagui::prelude::*;

pub fn view() -> impl View {
    let done = signal(7.0);
    col![
        row![
            text(move || format!("{} of 24 files", done.get())).flex(1),
            button("Next file").on_click(
                move || done.update(|d| *d = if *d >= 24.0 { 0.0 } else { *d + 1.0 })
            ),
        ]
        .align(Alignment::Center)
        .width(392.0),
        progress_bar(done).max(24.0).width(392.0),
        text("Looking for printers").muted(),
        progress_bar(0.0).indeterminate(true).width(392.0),
        row![progress_ring().size(20.0), text("Connecting").muted()]
            .gap(10)
            .align(Alignment::Center),
    ]
    .gap(14)
    .padding(24)
}
