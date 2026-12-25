use sagui::prelude::*;

const CITIES: [&str; 9] = [
    "Belém",
    "Curitiba",
    "Fortaleza",
    "Lisbon",
    "Manaus",
    "Porto",
    "Recife",
    "Salvador",
    "São Paulo",
];

pub fn view() -> impl View {
    let from = signal(Some("Recife"));
    let stops = signal(vec!["Lisbon", "Porto"]);
    row![
        select_of(signal(CITIES.to_vec()))
            .field_label("From")
            .search()
            .selected(from)
            .flex(1),
        select_of(signal(CITIES.to_vec()))
            .field_label("Stops")
            .placeholder("Add a city")
            .search()
            .clearable()
            .max_selected(4)
            .selected_many(stops)
            .flex(1),
    ]
    .gap(16)
    .padding(24)
}
