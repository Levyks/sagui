//! Run with cargo run --example hello_world.
use sagui::prelude::*;

fn main() {
    App::new().title("Hello, sagui!").size(360, 160).run(|| {
        let count = signal(0);
        col![
            text("Hello, sagui!").heading(),
            text(move || format!("Clicks: {}", count.get())),
            button("Click me")
                .primary()
                .on_click(move || count.update(|n| *n += 1)),
        ]
        .gap(12)
        .padding(20)
    });
}
