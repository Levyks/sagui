use sagui::{icons, prelude::*};

const PATH: [&str; 4] = ["Archive", "Photographs", "Harbour", "1964"];

pub fn view() -> impl View {
    let depth = signal(PATH.len());
    col![
        breadcrumbs(move || {
            PATH[..depth.get()]
                .iter()
                .enumerate()
                .map(|(i, name)| {
                    let step = crumb(*name).on_click(move || depth.set(i + 1));
                    if i == 0 { step.icon(icons::HOUSE) } else { step }
                })
                .collect::<Vec<_>>()
        }),
        button("Back to 1964")
            .enabled(move || depth.get() < PATH.len())
            .on_click(move || depth.set(PATH.len())),
    ]
    .gap(16)
    .padding(24)
}
