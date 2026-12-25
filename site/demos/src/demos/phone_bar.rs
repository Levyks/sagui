use sagui::{icons, prelude::*};

pub fn view() -> impl View {
    let page = |title: &'static str, about: &'static str| {
        col![text(title).title(), text(about).wrap().muted()].gap(8).padding(16)
    };
    navigation_view(
        signal(0),
        vec![
            nav_item(
                "Today",
                page("Today", "Low tide at 10:20. Light wind from the east."),
            )
            .icon(icons::SUN),
            nav_item("Week", page("Week", "Spring tide on Tuesday."))
                .icon(icons::CALENDAR_DAYS)
                .badge("1"),
            nav_item("Places", page("Places", "Three beaches are saved."))
                .icon(icons::BOOKMARK),
        ],
    )
    .display_mode(PaneDisplayMode::Auto)
    .bottom_bar()
}
