use sagui::{icons, prelude::*};

pub fn view() -> impl View {
    row![
        icon(icons::FOLDER).size(16.0),
        icon(icons::FOLDER).size(24.0).muted(),
        icon(icons::CHART_LINE).size(24.0).accent(),
        icon(icons::CHECK).size(24.0).success(),
        icon(icons::TRASH_2).size(24.0).danger(),
        icon(icons::SETTINGS).size(36.0),
    ]
    .gap(20)
    .align(Alignment::Center)
    .padding(24)
}
