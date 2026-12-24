use sagui::prelude::*;

pub fn view() -> impl View {
    let today = SimpleDate::new(2026, 12, 24);
    let day = signal(today);
    let stay = signal(Some((today.add_days(4), today.add_days(11))));
    let at = signal(Some(SimpleTime::new(14, 30)));
    col![
        row![
            date_picker(day).label("Delivery").width(170.0),
            col![text("At"), time_input(at).step_minutes(15).accessible_label("At")].gap(6),
        ]
        .gap(16),
        col![
            text("Stay"),
            date_range_picker(stay)
                .accessible_label("Stay")
                .presets([
                    ("Next 7 days", (today, today.add_days(6))),
                    ("Next 30 days", (today, today.add_days(29))),
                ])
                .clearable(),
        ]
        .gap(6),
        text(move || match stay.get() {
            Some((from, to)) => format!("{} nights", to.days_since(from)),
            None => "Choose when to stay".to_owned(),
        })
        .muted(),
    ]
    .gap(16)
    .padding(24)
}
