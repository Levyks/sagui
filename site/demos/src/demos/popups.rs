use sagui::prelude::*;

pub fn view() -> impl View {
    let open = signal(true);
    let done = signal(true);
    let mine = signal(false);
    row![
        popup(open, button("Filter").on_click(move || open.set(true)), move || {
            card(
                col![checkbox("Show finished", done), checkbox("Only mine", mine)]
                    .gap(10),
            )
        },)
        .placement(PopupPlacement::Bottom)
    ]
    .padding(24)
}
