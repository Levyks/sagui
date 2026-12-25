use sagui::{icons, prelude::*};

pub fn view() -> impl View {
    let boxes = signal(0);
    stack![
        show(
            move || boxes.get() == 0,
            empty_state("No boxes yet")
                .icon(icons::ARCHIVE)
                .description("A box groups things that travel together.")
                .action(button("Add a box").primary().on_click(move || boxes.set(1))),
        ),
        show(
            move || boxes.get() > 0,
            row![
                text(move || format!("{} in the van", boxes.get())),
                button("Add").on_click(move || boxes.update(|b| *b += 1)),
                button("Unload").quiet().on_click(move || boxes.set(0)),
            ]
            .gap(10)
            .align(Alignment::Center)
            .padding(24),
        ),
    ]
}
