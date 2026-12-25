//! A page with a real mistake, for the site's page on the inspector: `src/data/inspected`
//! has what the inspector said about it, and `public/inspected` its pictures.
//!
//!     sagui-inspect run -- cargo run --example settings --features window,sagui/inspect
//!
//! With `-- corrected` at the end, without the mistake.
use sagui::prelude::*;

fn settings() -> impl View {
    let sound = signal(true);
    let locked = signal(false);
    let about = signal("Mentions");
    let name = signal("Marina Lopes".to_owned());
    col![
        text("Notifications").title(),
        text_input(name).label("Your name"),
        checkbox("Play a sound for new messages", sound),
        checkbox("Show messages on the lock screen", locked),
        segmented(["Everything", "Mentions", "Nothing"], about).label(|about| about),
        row![button("Discard"), button("Save changes").primary()].gap(8),
    ]
    .gap(16)
    .stretch()
}

/// Meant to be in the middle. But a spacer takes room as `flex(1)` does, so the page
/// gets a third of the window.
fn squeezed() -> impl View {
    row![spacer(), settings().flex(1), spacer()].padding(24)
}

fn corrected() -> impl View {
    col![settings().centered(360.0)].padding(24)
}

fn main() {
    let app = App::new().title("Settings").size(520, 400);
    if std::env::args().any(|arg| arg == "corrected") {
        app.run(corrected);
    } else {
        app.run(squeezed);
    }
}
