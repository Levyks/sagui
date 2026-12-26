use sagui::prelude::*;

const TREES: [(&str, &str, &str); 4] = [
    ("Oak", "Quercus robur", "Holds its brown leaves far into winter."),
    ("Birch", "Betula pendula", "First to grow on bare ground."),
    ("Beech", "Fagus sylvatica", "Lets little light through to the ground."),
    ("Larch", "Larix decidua", "A conifer that drops its needles."),
];

pub fn view() -> impl View {
    let chosen = signal(Some("Oak"));
    let tree = move |part: fn(&(&str, &str, &str)) -> String| {
        TREES.iter().find(|tree| Some(tree.0) == chosen.get()).map_or(String::new(), part)
    };
    master_detail(
        Binding::new(move || chosen.get().is_some(), move |_| chosen.set(None)),
        list(TREES.map(|tree| tree.0).to_vec(), |name| *name)
            .label(|name| name)
            .selected(chosen)
            .accessible_label("Trees"),
        col![
            text(move || tree(|t| t.0.to_owned())).heading(),
            text(move || tree(|t| t.1.to_owned())).muted(),
            text(move || tree(|t| t.2.to_owned())).wrap(),
        ]
        .gap(8)
        .stretch()
        .padding(24),
    )
    .empty(empty_state("Choose a tree"))
    .min_list(200.0)
    .min_detail(260.0)
}
