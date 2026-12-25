use sagui::{icons, prelude::*};

pub fn view() -> impl View {
    let open = signal(false);
    let order = signal("Newest first");
    col![
        text("Photographs").title(),
        button(move || order.get().to_owned())
            .icon(icons::ARROW_UP_DOWN)
            .on_click(move || open.set(true)),
        bottom_sheet(open, move || {
            radio_group(["Newest first", "Oldest first", "By name"], order)
                .label(|order| order)
                .on_change(move |_| open.set(false))
        })
        .title("Order"),
    ]
    .gap(16)
    .padding(16)
}
