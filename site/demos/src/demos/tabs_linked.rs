use sagui::prelude::*;

type Pages = [Signal<Vec<&'static str>>; 2];

pub fn view() -> impl View {
    let sides: Pages = [signal(vec!["Letter", "Notes", "Map"]), signal(vec!["Photo"])];
    let shown = [signal(Some("Letter")), signal(Some("Photo"))];
    let link = tab_link(move |moved: TabMove<&'static str>| {
        let mut both = sides.map(|side| side.get()).to_vec();
        if moved.apply(&mut both, |name| *name) {
            for (side, tabs) in sides.iter().zip(both) {
                side.set(tabs);
            }
            shown[moved.to].set(Some(moved.key));
        }
    });
    let strip = |side: usize| {
        keyed_tabs(
            sides[side],
            shown[side],
            |name| *name,
            |name| name.to_string(),
            |name| {
                col![text(format!("This is the {}.", name.to_lowercase())).wrap().muted()]
                    .padding(16)
            },
        )
        .linked(&link, side)
        .on_reorder(move |moved| {
            sides[side].update(|tabs| {
                moved.apply(tabs, |name| *name);
            })
        })
    };
    hsplitter(signal(0.5), strip(0), strip(1))
}
