use sagui::{icons, prelude::*};

use std::collections::HashSet;

struct Place {
    name: &'static str,
    inside: Vec<Place>,
}

fn place(name: &'static str, inside: Vec<Place>) -> Place {
    Place { name, inside }
}

pub fn view() -> impl View {
    let rooms = signal(vec![
        place(
            "North building",
            vec![
                place(
                    "Workshop",
                    vec![place("Lathe", vec![]), place("Paint booth", vec![])],
                ),
                place("Office", vec![]),
            ],
        ),
        place("Warehouse", vec![place("Aisle 1", vec![]), place("Aisle 2", vec![])]),
    ]);
    let search = signal(String::new());
    let checked = signal(CheckSet::default());
    col![
        text_input(search)
            .placeholder("Filter")
            .accessible_label("Filter")
            .icon(icons::SEARCH)
            .clearable(true),
        tree(rooms, |p| p.name)
            .children(|p| &p.inside)
            .label(|p| p.name)
            .expanded(signal(HashSet::from(["North building", "Workshop", "Warehouse"])))
            .checkboxes()
            .checked(checked)
            .filter_text(search)
            .accessible_label("Places")
            .flex(1),
    ]
    .gap(12)
    .stretch()
    .padding(24)
    .width(420.0)
}
