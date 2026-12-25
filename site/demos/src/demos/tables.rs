use sagui::prelude::*;

#[derive(Clone)]
struct Part {
    code: &'static str,
    name: &'static str,
    stock: u32,
    price: f64,
}

pub fn view() -> impl View {
    let parts = signal(
        [
            ("BR-104", "Bearing, sealed", 240, 6.45),
            ("GS-020", "Gasket set", 12, 18.95),
            ("HS-311", "Hose, 2 m", 0, 24.25),
            ("PL-007", "Pulley", 58, 31.75),
            ("SC-650", "Screws, box of 100", 730, 9.15),
            ("VL-118", "Valve, brass", 7, 47.55),
        ]
        .map(|(code, name, stock, price)| Part { code, name, stock, price })
        .to_vec(),
    );
    let picked = signal(vec!["GS-020"]);
    col![
        table(parts, |p| p.code)
            .columns([
                Column::text("Code", |p: &Part| p.code).width(96),
                Column::text("Part", |p: &Part| p.name).flex(1).min_width(140),
                Column::number("Price", |p: &Part| p.price).width(90),
                Column::number("In stock", |p: &Part| f64::from(p.stock)).width(100),
                Column::view("", |row: Row<Part>| {
                    show(
                        move || row.with(|p| p.stock < 15),
                        badge(move || {
                            if row.with(|p| p.stock) == 0 { "None left" } else { "Low" }
                                .to_owned()
                        })
                        .tone(move || {
                            if row.with(|p| p.stock) == 0 {
                                BadgeTone::Danger
                            } else {
                                BadgeTone::Warning
                            }
                        }),
                    )
                })
                .width(104),
            ])
            .selected_many(picked)
            .copyable()
            .configurable_columns()
            .accessible_label("Parts")
            .flex(1),
        text(move || format!(
            "{} selected. Click a header to sort, drag its edge to resize.",
            picked.with(Vec::len)
        ))
        .wrap()
        .muted(),
    ]
    .gap(12)
    .stretch()
    .padding(24)
}
