use sagui::prelude::*;

pub fn view() -> impl View {
    let seats = signal(2u32);
    let price = signal(38.5f64);
    col![
        wrap_panel((
            number_input(seats).label("Seats").range(1, 40).width(140.0),
            number_input(price)
                .label("Price each")
                .decimals(2)
                .step(0.5)
                .range(0.0, 500.0)
                .width(160.0),
        ))
        .gap(14),
        text(move || format!("Total {:.2}", f64::from(seats.get()) * price.get()))
            .heading(),
    ]
    .gap(16)
    .padding(24)
}
