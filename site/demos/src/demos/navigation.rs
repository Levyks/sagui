use sagui::{icons, prelude::*};

pub fn view() -> impl View {
    let page = signal(0);
    let body = |title: &'static str, about: &'static str| {
        col![text(title).title().wrap(), text(about).wrap().muted()].gap(8).padding(24).stretch()
    };
    navigation_view(
        page,
        vec![
            nav_item("Home", body("Good morning", "Two deliveries arrive before noon."))
                .icon(icons::HOUSE),
            nav_item(
                "Deliveries",
                body("Deliveries", "Six this week, two of them late."),
            )
            .icon(icons::ARCHIVE)
            .badge("2"),
            nav_item("Settings", body("Settings", "Units, language and printers."))
                .icon(icons::SETTINGS),
        ],
    )
    .pane_width(180.0)
}
