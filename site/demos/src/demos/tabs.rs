use sagui::prelude::*;

pub fn view() -> impl View {
    let page = signal(0);
    let page_of = |body: &'static str| col![text(body).wrap()].padding(16).stretch();
    tab_control(
        page,
        vec![
            tab_item(
                "Overview",
                page_of("A stone house from 1912, two streets from the river."),
            ),
            tab_item(
                "Rooms",
                page_of("Three bedrooms, a study, and a kitchen that opens on the yard."),
            )
            .badge("5"),
            tab_item(
                "Papers",
                page_of("The deed and the last survey are at the notary."),
            ),
        ],
    )
}
