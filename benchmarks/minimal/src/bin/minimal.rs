//! Every basic control, with none of its optional features. What the features need
//! must not be in this binary: see `../../check.ps1`.

use sagui::prelude::*;

#[derive(Clone)]
struct Item {
    id: u32,
    name: String,
}

fn main() {
    App::new().run(|| {
        let items = signal(vec![Item {
            id: 1,
            name: "one".into(),
        }]);
        let text = signal(String::new());
        let chosen = signal(None::<u32>);
        let page = signal(0usize);
        let open = signal(Some(1u32));
        // Two stacks: one takes at most twelve views.
        vstack((
            vstack((
                label("label"),
                button("button"),
                checkbox("checkbox", signal(false)),
                text_box(text),
                password_box(text),
                multi_line_text_box(text),
                number_input(signal(1.0)),
                text_block("text"),
                markup_text_block(vec![Run::new("no link")]),
                border(label("border")),
                navigation_view(signal(0), vec![nav_item("item", label("page"))]),
            )),
            vstack((
                list(items, |i| i.id).label(|i| &i.name),
                table(items, |i| i.id).columns([Column::text("Name", |i: &Item| &i.name)]),
                tree(items, |i| i.id).label(|i| &i.name),
                select(items, |i| i.id).label(|i| &i.name).selected(chosen),
                tab_control(page, vec![tab_item("tab", label("page"))]),
                keyed_tabs(items, open, |i| i.id, |i| i.name.clone(), |_| label("page")),
            )),
        ))
    });
}
