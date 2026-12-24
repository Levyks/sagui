use sagui::prelude::*;

pub fn view() -> impl View {
    let count = signal(0);

    col![
        text(move || format!("Count: {}", count.get())).title(),
        row![
            button("Increment")
                .primary()
                .on_click(move || count.update(|n| *n += 1)),
            button("Reset")
                .enabled(move || count.get() != 0)
                .on_click(move || count.set(0)),
        ]
        .gap(8),
    ]
    .gap(16)
    .padding(24)
}
