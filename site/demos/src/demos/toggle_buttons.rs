use sagui::prelude::*;

pub fn view() -> impl View {
    let grid = signal(true);
    let snap = signal(false);
    let rulers = signal(false);
    col![
        row![
            toggle_button("Grid", grid),
            toggle_button("Snap", snap).enabled(grid),
            toggle_button("Rulers", rulers),
        ]
        .gap(8),
        text(move || match (grid.get(), snap.get()) {
            (true, true) => "Shapes jump to the nearest line.",
            (true, false) => "Lines are shown, and nothing jumps to them.",
            _ => "Snap needs the grid.",
        }
        .to_owned())
        .wrap()
        .muted(),
    ]
    .gap(14)
    .padding(24)
}
