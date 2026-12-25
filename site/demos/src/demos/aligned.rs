use sagui::prelude::*;

pub fn view() -> impl View {
    let product = signal("Varnish".to_owned());
    let amount = signal(2u32);
    let gift = signal(false);
    wrap_panel((
        text_input(product)
            .label("Product")
            .hint("As on the shelf")
            .required()
            .width(240),
        number_input(amount).label("Quantity").range(1, 99).width(110),
        checkbox("Gift", gift),
        button("Add").primary(),
    ))
    .gap(12)
    .align_controls()
    .padding(24)
}
