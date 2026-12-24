//! A separate workspace keeps the rest of the suite from enabling missing features.
use sagui::prelude::*;

fn counter() -> impl View {
    let count = RwSignal::new(0);
    vstack((
        label(move || format!("Count: {}", count.get())),
        button("Increment").on_click(move |_| count.update(|n| *n += 1)),
    ))
    .spacing(8.0)
}

#[cfg(not(feature = "headless"))]
fn main() {
    App::new().size(320.0, 200.0).run(counter);
}

#[cfg(feature = "headless")]
fn main() {
    use sagui::core::accesskit::Role;
    let ui = sagui::headless::TestHarness::new(counter());
    assert!(
        ui.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| node.role() == Role::Button && node.label() == Some("Increment"))
    );
}
