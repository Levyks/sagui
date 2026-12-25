use sagui::prelude::*;

pub fn view() -> impl View {
    let open = signal(false);
    let name = signal("Quarterly plan".to_owned());
    let draft = signal(String::new());
    col![
        text(move || name.get()).heading(),
        button("Rename").on_click(move || {
            draft.set(name.get());
            open.set(true);
        }),
        dialog(open, move || {
            form![
                text_input(draft).label("Name").required(),
                dialog_buttons((
                    button("Cancel").on_click(move || open.set(false)),
                    submit_button("Rename"),
                )),
            ]
            .gap(16)
            .on_submit(move || {
                name.set(draft.get());
                open.set(false);
            })
        })
        .title("Rename the document")
        .width(340.0),
    ]
    .gap(14)
    .padding(24)
}
