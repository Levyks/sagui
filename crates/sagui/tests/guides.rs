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

    // `+ use<>` says that the returned view borrows nothing from `order`.
    fn status_cell(order: &Order) -> impl View + use<> {
        text(status(order)).bold()
    }

    fn orders(rows: Signal<Vec<Order>>) -> impl View {
        table(rows, |order| order.id)
            .column_text("Customer", |order| &order.customer)
            .column("Status", |order| status(order).to_owned())
            .cell_view(status_cell)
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
                .column_text("Name", |person| person.1)
                .selected(selected)
        });

        // The row, its cell and the painted name are one match.
        ui.by_text("Ada").click();
        assert_eq!(selected.get(), Some(1));
        ui.by_role(Role::GridCell).name("Ada").expect_visible();
    }
}
