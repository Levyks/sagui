use sagui::prelude::*;

pub fn view() -> impl View {
    let volume = signal(62.0);
    let hours = signal((9.0, 17.5));
    let clock = |h: f64| format!("{:02}:{:02}", h as u32, (h.fract() * 60.0) as u32);
    col![
        text("Volume"),
        slider(volume, 0.0, 100.0)
            .step(1.0)
            .width(320.0)
            .show_value(|v| format!("{v:.0}%"))
            .accessible_label("Volume"),
        text("Open"),
        range_slider(hours, 0.0, 24.0)
            .step(0.5)
            .width(320.0)
            .accessible_label("Opening hours"),
        text(move || {
            let (from, to) = hours.get();
            format!("From {} to {}", clock(from), clock(to))
        })
        .muted(),
    ]
    .gap(10)
    .padding(24)
}
