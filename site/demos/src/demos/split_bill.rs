use sagui::prelude::*;

pub fn view() -> impl View {
    let bill = signal(84.0);
    let people = signal(3u32);
    let tip = signal(10.0);
    let each = move || {
        let total = bill.get() * (1.0 + tip.get() / 100.0);
        total / f64::from(people.get())
    };

    col![
        row![
            number_input(bill)
                .label("Bill")
                .decimals(2)
                .range(0.0, 9999.0)
                .flex(3),
            number_input(people)
                .label("People")
                .range(1, 20)
                .flex(2),
        ]
        .gap(12),
        slider(tip, 0.0, 30.0)
            .step(1.0)
            .label("Tip")
            .show_value(|t| format!("{t:.0}%"))
            .fill_width(),
        text(move || format!("{:.2} each", each())).title(),
    ]
    .gap(20)
    .padding(24)
    .stretch()
}
