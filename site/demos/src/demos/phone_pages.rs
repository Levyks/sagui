use sagui::prelude::*;

const TOWNS: [(&str, &str); 3] = [
    ("Olinda", "Steep streets, tiled houses and a view over the sea."),
    ("Paraty", "A harbour town whose streets flood gently at high tide."),
    ("Tiradentes", "Workshops and a golden church under the mountains."),
];

pub fn view() -> impl View {
    let pages = Pages::new();
    let towns = TOWNS.map(|(name, about)| {
        button(name)
            .on_click(move || {
                pages.push(name, move || col![text(about).wrap()].padding(16))
            })
            .boxed()
    });
    page_stack(
        pages,
        col![text("Towns").title(), vstack(Vec::from(towns)).gap(8).stretch(),]
            .gap(16)
            .padding(16)
            .stretch(),
    )
}
