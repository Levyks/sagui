//! The examples in `docs/`, copied so that they are compiled and run.
#![cfg(feature = "headless")]

/// docs/data-controls.md
mod cells {
    use sagui::prelude::*;

    struct Order {
        id: u64,
        customer: String,
        late: bool,
    }

    fn status(order: &Order) -> &'static str {
        if order.late { "Late" } else { "On time" }
    }

    // The handle follows the order, so the text changes without a new cell.
    fn status_cell(order: Row<Order>) -> impl View {
        text(move || order.with(|order| status(order).to_owned())).bold()
    }

    fn orders(rows: Signal<Vec<Order>>) -> impl View {
        table(rows, |order| order.id).columns([
            Column::text("Customer", |order: &Order| &order.customer),
            Column::view("Status", status_cell).as_text(|order| status(order).to_owned()),
        ])
    }

    #[test]
    fn helper_cells_render() {
        let mut ui = sagui::headless::TestApp::new(orders(signal(vec![Order {
            id: 1,
            customer: "Ada".into(),
            late: true,
        }])));
        ui.cell("Late").expect_visible();
    }
}

/// docs/forms.md
mod search {
    use sagui::prelude::*;

    fn add_member(people: Signal<Vec<(u64, String)>>, added: Signal<Option<u64>>) -> impl View {
        let query = signal(String::new());
        let picked = signal(None::<u64>);

        form![
            // Consumes Enter, so typing a query and pressing Enter does not add anyone.
            text_input(query).label("Search").on_submit(|| ()),
            list(people, |person| person.0)
                .label(|person| &person.1)
                .filter(move |person| {
                    query.with(|q| person.1.to_lowercase().contains(&q.to_lowercase()))
                })
                .selected(picked)
                .height(160),
            submit_button("Add"),
        ]
        .on_submit(move || added.set(picked.get()))
    }

    #[test]
    fn enter_in_the_search_field_does_not_submit() {
        use sagui::core::event::{Key, Modifiers};
        let added = signal(None::<u64>);
        let people = signal(vec![(1, "Ada".to_owned())]);
        let mut ui = sagui::headless::TestApp::new(add_member(people, added));
        ui.option("Ada").click();
        ui.input("Search").fill("ad");
        ui.press_key(Key::Enter, Modifiers::empty());
        assert_eq!(added.get(), None);
        ui.button("Add").click();
        assert_eq!(added.get(), Some(1));
    }
}

/// docs/reactivity.md
mod layers {
    use sagui::prelude::*;

    fn products(names: Signal<Vec<String>>) -> impl View {
        let empty = move || names.with(Vec::is_empty);
        stack![
            list(names, |name| name.clone()).format_label(String::clone),
            show(empty, text("No products yet")),
        ]
    }

    #[test]
    fn the_message_shows_only_while_empty() {
        let names = signal(Vec::new());
        let mut ui = sagui::headless::TestApp::new(products(names));
        ui.expect_text("No products yet");
        names.set(vec!["Tea".into()]);
        ui.pump_frame();
        ui.by_text("No products yet").expect_count(0);
    }
}

/// docs/headless-testing.md
mod locate {
    use sagui::{
        headless::{Role, TestApp},
        prelude::*,
    };

    #[test]
    fn pick_a_person() {
        let selected = signal(None::<u32>);
        let mut ui = TestApp::builder().mount(|| {
            let people = signal(vec![(1u32, "Ada")]);
            table(people, |person| person.0)
                .columns([Column::text("Name", |person: &(u32, &str)| person.1)])
                .selected(selected)
        });

        // The row, its cell and the painted name are one match.
        ui.by_text("Ada").click();
        assert_eq!(selected.get(), Some(1));
        ui.by_role(Role::GridCell).name("Ada").expect_visible();
    }
}

/// docs/popups.md
mod popups {
    use sagui::prelude::*;

    fn help() -> impl View {
        let open = signal(false);
        popup(
            open,
            button("Help").on_click(move || open.set(true)),
            || card(text("Press F1 for the manual.")),
        )
        .placement(PopupPlacement::Top)
    }

    fn sizes(chosen: RwSignal<&'static str>) -> impl View {
        button(move || format!("Size: {}", chosen.get())).on_click_with(move |cx| {
            let choice = move |name: &'static str| {
                button(name).on_click_with(move |cx| {
                    chosen.set(name);
                    cx.choose_popup();
                })
            };
            cx.popup(card(col![choice("Small"), choice("Large")]))
                .side(Side::Bottom)
                .focus(PopupFocus::MoveInside)
                .open();
        })
    }

    fn suggestions(query: RwSignal<String>, row: RwSignal<usize>) -> impl View {
        popup(signal(false), text_box(query), || text("Suggestions")).on_key(move |_, key, _| {
            match key {
                Key::Down => {
                    row.update(|r| *r += 1);
                    true
                }
                Key::Up => {
                    row.update(|r| *r = r.saturating_sub(1));
                    true
                }
                _ => false,
            }
        })
    }

    fn rename(open: RwSignal<bool>, name: RwSignal<String>, dirty: RwSignal<bool>) -> impl View {
        dialog(open, move || {
            col![
                text_box(name),
                button("Save").primary().on_click(move || open.set(false)),
            ]
        })
        .title("Rename")
        .default_action(move |_| open.set(false))
        .cancel(move |_| name.set(String::new()))
        .on_close_request(move || !dirty.get())
    }

    #[test]
    fn popup_examples_build() {
        let text = signal(String::new());
        let off = signal(false);
        let _ui = sagui::headless::TestApp::new(col![
            help(),
            sizes(signal("Small")),
            suggestions(text, signal(0)),
            rename(off, text, off),
        ]);
    }
}
