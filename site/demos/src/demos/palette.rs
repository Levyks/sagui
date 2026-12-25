use sagui::{icons, prelude::*};

pub fn view() -> impl View {
    let open = signal(false);
    let last = signal("Nothing has run yet.".to_owned());
    let run = move |name: &'static str| {
        action(name).run(move || last.set(format!("Ran “{name}”.")))
    };
    col![
        button("Find a command")
            .icon(icons::SEARCH)
            .shortcut_hint("Ctrl+K")
            .on_click(move || open.set(true)),
        text(move || last.get()).muted(),
        command_palette()
            .group(
                "File",
                [
                    run("New document").icon(icons::PLUS),
                    run("Export as PDF").icon(icons::DOWNLOAD).keywords("save print"),
                ]
            )
            .group(
                "View",
                [run("Zoom to fit"), run("Show the rulers"), run("Full screen")]
            )
            .group(
                "Settings",
                [run("Change the theme")
                    .icon(icons::SETTINGS)
                    .keywords("dark light colour")]
            )
            .shortcut(KeyChord::ctrl(Key::Char('k')))
            .open(open),
    ]
    .gap(14)
    .padding(24)
}
