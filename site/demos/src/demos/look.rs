use sagui::{icons, prelude::*};

pub fn view() -> impl View {
    let name = signal("Oficina do Porto".to_owned());
    let plan = signal("Yearly");
    let seats = signal(12u32);
    let mail = signal(true);
    let share = signal(false);
    let used = signal(64.0);
    col![
        row![
            text("Workspace").heading(),
            badge("Active").success(),
            spacer(),
            button("Save").primary().icon(icons::CHECK),
        ]
        .gap(10)
        .align(Alignment::Center),
        row![
            text_input(name).label("Name").flex(3),
            number_input(seats).label("Seats").range(1, 200).flex(2),
        ]
        .gap(12),
        segmented(["Monthly", "Yearly"], plan).label(|p| p),
        row![checkbox("Send receipts", mail), toggle_switch("Public page", share)]
            .gap(24)
            .align(Alignment::Center),
        slider(used, 0.0, 100.0)
            .step(1.0)
            .width(260.0)
            .show_value(|v| format!("{v:.0} GB"))
            .accessible_label("Storage"),
    ]
    .gap(18)
    .stretch()
    .padding(24)
}
