//! The smallest possible sagui application.
//!
//! Run with: cargo run --example hello_world

use sagui::prelude::*;

fn main() {
    // `App::new` builds a desktop window with the default backend
    // (native GDI on Windows, software rendering elsewhere).
    App::new()
        .title("Hello, sagui!")
        .size(360.0, 160.0)
        .run(|| {
            // The view builder runs ONCE. Anything that should update
            // over time reads a signal, so only the affected nodes
            // re-render — the tree itself is never rebuilt.
            let count = RwSignal::new(0);

            vstack((
                label("Hello, sagui!").font_size(22.0),
                // A tracked closure is a reactive binding: it re-evaluates
                // whenever any signal it reads changes.
                label(move || format!("Clicks: {}", count.get())),
                button("Click me").on_click(move |_| count.update(|c| *c += 1)),
            ))
            .spacing(12.0)
            .padding(20.0)
        });
}
