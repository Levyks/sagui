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
    let count = signal(0);
    col![
        text("Hello, sagui!").title(),
        text(move || format!("Count: {}", count.get())).heading(),
        row![
            button("Increment")
                .primary()
                .on_click(move || count.update(|c| *c += 1)),
            button("Decrement").on_click(move || count.update(|c| *c -= 1)),
            button("Reset").quiet().on_click(move || count.set(0)),
        ]
        .gap(10),
        button("Exit").on_click_with(|cx| cx.close_window()),
    ]
    .gap(16)
    .padding(24)
}

#[cfg(all(test, feature = "headless"))]
#[test]
fn counter_flow() {
    let mut app = sagui::headless::TestApp::builder()
        .size(420, 260)
        .mount(build);
    app.button("Increment").click();
    app.expect_text("Count: 1");
    app.button("Decrement").click();
    app.expect_text("Count: 0");
    app.button("Reset").click();
    app.expect_no_overflow();
}
