use sagui::prelude::*;

pub fn view() -> impl View {
    let day = signal(SimpleDate::new(2026, 12, 24));
    wrap_panel((
        calendar(day),
        text(move || format!("Chosen: {}", day.get().format_iso())).muted(),
    ))
    .gap(20)
    .padding(24)
}
