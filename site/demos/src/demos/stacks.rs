use sagui::prelude::*;

pub fn view() -> impl View {
    let gap = signal(12.0);
    let wide = signal(true);
    let block = |name: &'static str| card(text(name)).padding(Insets::uniform(12.0));
    col![
        wrap_panel((
            text("Gap"),
            slider(gap, 0.0, 40.0)
                .step(1.0)
                .width(180.0)
                .show_value(|v| format!("{v:.0}"))
                .accessible_label("Gap"),
            checkbox("Let the middle one grow", wide),
        ))
        .gap(14)
        .align_controls(),
        row![
            block("First"),
            block("Second").flex(move || if wide.get() { 1.0 } else { 0.0 }),
            block("Third"),
        ]
        .gap(gap),
    ]
    .gap(18)
    .stretch()
    .padding(24)
}
