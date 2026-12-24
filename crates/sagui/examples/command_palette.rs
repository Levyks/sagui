//! A command palette over the actions an application already has. Press Ctrl+K.

use sagui::prelude::*;

#[cfg(feature = "sw")]
mod support;

fn main() {
    #[cfg(feature = "sw")]
    if support::capture_if_requested(640.0, 420.0, build) {
        return;
    }
    App::new()
        .title("sagui: command palette")
        .size(640.0, 420.0)
        .run(build);
}

fn build() -> impl View {
    let last = signal(String::from("Press Ctrl+K"));
    let ran = move |name: &'static str| action(name).run(move || last.set(format!("Ran {name}")));
    let dirty = signal(false);
    let open = ran("Open file").shortcut(KeyChord::ctrl(Key::Char('o')));
    let save = ran("Save")
        .shortcut(KeyChord::ctrl(Key::Char('s')))
        .enabled(move || dirty.get());
    let show = signal(false);
    col![
        text(move || last.get()).heading(),
        checkbox("Unsaved changes", dirty),
        button("Commands").on_click(move || show.set(true)),
        command_palette()
            .group("File", [open, save, ran("Close window")])
            .group("View", [ran("Zoom in"), ran("Zoom out")])
            .actions([ran("Settings")])
            .shortcut(KeyChord::ctrl(Key::Char('k')))
            .open(show),
    ]
    .gap(12)
    .padding(24)
}

#[cfg(all(test, feature = "headless"))]
#[test]
fn a_command_is_searched_and_run() {
    let mut app = sagui::headless::TestApp::builder()
        .size(640, 420)
        .mount(build);
    app.press_key(Key::Char('k'), Modifiers::CTRL);
    app.type_text("zoom o");
    app.press_key(Key::Enter, Modifiers::empty());
    app.expect_text("Ran Zoom out");
}
