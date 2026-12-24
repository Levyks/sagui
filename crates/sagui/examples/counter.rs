use sagui::prelude::*;

#[cfg(feature = "sw")]
mod support;

fn main() {
    #[cfg(feature = "sw")]
    if support::capture_if_requested(420.0, 260.0, build) {
        return;
    }
    App::new()
        .title("sagui — Counter")
        .size(420.0, 260.0)
        .run(build);
}

fn build() -> impl View {
    let count = RwSignal::new(0);

    vstack((
        label("Hello, sagui!").font_size(24.0),
        label(move || format!("Count: {}", count.get())).font_size(20.0),
        hstack((
            button("Increment").on_click(move || count.update(|c| *c += 1)),
            button("Decrement").on_click(move || count.update(|c| *c -= 1)),
            button("Reset").on_click(move || count.set(0)),
        ))
        .spacing(10.0),
        button("Exit").on_click_with(|cx| cx.close_window()),
    ))
    .spacing(16.0)
    .padding(24.0)
}
