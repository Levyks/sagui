use sagui::{icons, prelude::*};

pub fn view() -> impl View {
    let last = signal("Right-click the page, or open a menu.".to_owned());
    let run = move |what: &'static str| {
        move |_: &mut Cx<'_>| last.set(format!("Chose {what}."))
    };
    col![
        menu_bar(vec![
            (
                "File",
                vec![
                    MenuItem::action("New", run("New")).shortcut("Ctrl+N"),
                    MenuItem::submenu(
                        "Open recent",
                        vec![
                            MenuItem::action("budget.csv", run("budget.csv")),
                            MenuItem::action("letters.txt", run("letters.txt")),
                        ]
                    ),
                    MenuItem::separator(),
                    MenuItem::action("Save", run("Save")).shortcut("Ctrl+S"),
                ]
            ),
            (
                "Edit",
                vec![
                    MenuItem::action("Undo", run("Undo"))
                        .icon(icons::UNDO)
                        .shortcut("Ctrl+Z"),
                    MenuItem::action("Paste", run("Paste")).enabled(false),
                ]
            ),
        ]),
        context_menu(
            col![text(move || last.get()).muted()].padding(24).fill_width(),
            vec![
                MenuItem::action("Copy", run("Copy")).icon(icons::COPY),
                MenuItem::action("Delete", run("Delete")).icon(icons::TRASH_2).danger(),
            ],
        )
        .flex(1),
    ]
}
