use sagui::{icons, prelude::*};
use sagui_charts::sparkline;

pub fn view() -> impl View {
    let orders = signal(vec![12.0, 18.0, 15.0, 22.0, 19.0, 27.0, 31.0]);
    let opened = signal(0u32);
    let cards = uniform_grid((
        metric_card("Orders today", move || orders.with(|o| format!("{:.0}", o[o.len() - 1])))
            .icon(icons::SHOPPING_CART)
            .line("4 more than yesterday")
            .chart(sparkline(orders).area().accessible_label("Orders of a week").height(36.0))
            .on_click(move || opened.update(|n| *n += 1)),
        metric_card("To be sent", "8")
            .icon(icons::PACKAGE)
            .line("2 are late")
            .line_tone(BadgeTone::Warning)
            .line(move || format!("Clicks on the first card: {}", opened.get())),
    ))
    .min_column_width(220.0)
    .gap(14.0);
    col![cards].stretch().padding(24)
}
