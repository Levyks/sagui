use sagui::prelude::*;

pub fn view() -> impl View {
    let cell = |name: &'static str| card(text(name)).padding(Insets::uniform(12.0));
    grid((
        cell("Header").grid_cell(0, 0).col_span(3),
        cell("Menu").grid_cell(1, 0).row_span(2),
        cell("Content").grid_cell(1, 1).col_span(2),
        cell("Left note").grid_cell(2, 1),
        cell("Right note").grid_cell(2, 2),
    ))
    .columns([GridLength::Px(140.0), GridLength::STAR, GridLength::STAR])
    .rows([GridLength::Auto, GridLength::STAR, GridLength::Auto])
    .gap(8)
    .padding(24)
}
