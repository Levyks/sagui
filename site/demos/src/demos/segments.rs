use sagui::prelude::*;

pub fn view() -> impl View {
    let period = signal("Month");
    col![
        segmented(["Day", "Week", "Month", "Year"], period).label(|p| p),
        text(move || match period.get() {
            "Day" => "Thursday, 24 December",
            "Week" => "21 to 27 December",
            "Month" => "December 2026",
            _ => "2026",
        }
        .to_owned())
        .heading(),
    ]
    .gap(16)
    .padding(24)
}
