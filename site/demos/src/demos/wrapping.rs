use sagui::prelude::*;

pub fn view() -> impl View {
    let names = [
        "Cedar",
        "Ipê",
        "Jacaranda",
        "Rosewood",
        "Araucaria",
        "Brazilwood",
        "Mahogany",
        "Cinnamon",
        "Peroba",
        "Imbuia",
    ];
    let width = signal(420.0);
    col![
        slider(width, 180.0, 640.0).width(220.0).accessible_label("Width"),
        wrap_panel(names.map(|n| badge(n).boxed()).into_iter().collect::<Vec<_>>())
            .gap(8)
            .width(width),
    ]
    .gap(16)
    .padding(24)
}
