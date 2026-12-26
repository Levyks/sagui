use sagui::prelude::*;

pub fn view() -> impl View {
    let part = |name: &'static str| card(text(name).wrap().muted()).padding(12.0);
    dock_panel((
        part("Top, as wide as there is").dock_top(),
        part("Bottom").dock_bottom(),
        part("Left").dock_left(),
        part("Right").dock_right(),
        part("The last one takes the rest"),
    ))
    .spacing(8.0)
    .padding(24.0)
}
