use sagui::{icons, prelude::*};

pub fn view() -> impl View {
    let last = signal("Nothing yet".to_owned());
    let run = move |what: &'static str| move |_: &mut Cx<'_>| last.set(what.to_owned());
    col![
        row![
            split_button(
                "Merge",
                run("Merged"),
                vec![
                    MenuItem::action("Squash and merge", run("Squashed and merged")),
                    MenuItem::action("Rebase and merge", run("Rebased and merged")),
                ]
            ),
            drop_down_button(
                "Export",
                vec![
                    MenuItem::action("PDF", run("Exported a PDF")).icon(icons::FILE_TEXT),
                    MenuItem::action("Spreadsheet", run("Exported a spreadsheet"))
                        .icon(icons::TABLE),
                    MenuItem::separator(),
                    MenuItem::action("Print", run("Sent to the printer"))
                        .shortcut("Ctrl+P"),
                ]
            ),
        ]
        .gap(10),
        text(move || last.get()).muted(),
    ]
    .gap(14)
    .padding(24)
}
