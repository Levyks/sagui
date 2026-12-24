//! Exercise the facade outside the workspace feature graph.
use sagui::prelude::*;

fn counter() -> impl View {
    let count = signal(0);
    col![
        text(move || format!("Count: {}", count.get())).heading(),
        row![
            button("Increment")
                .primary()
                .on_click(move || count.update(|n| *n += 1)),
            button("Reset").on_click(move || count.set(0)),
        ]
        .gap(8),
    ]
    .gap(12)
    .padding(20)
}

#[cfg(not(feature = "headless"))]
fn main() {
    App::new().title("Counter").size(360, 160).run(counter);
}
#[cfg(feature = "headless")]
fn main() {
    let mut ui = sagui::headless::TestApp::builder().mount(counter);
    ui.button("Increment").click();
    ui.expect_text("Count: 1");
    ui.button("Reset").click();
    ui.expect_text("Count: 0");
}
