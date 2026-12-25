#![cfg(feature = "headless")]
use sagui::{
    core::accesskit::{Action, Role},
    headless::TestApp,
    prelude::*,
};
use std::{cell::Cell, collections::HashSet, rc::Rc};

// This type deliberately doesn't implement Clone.
struct Item {
    id: u64,
    name: &'static str,
    qty: u32,
}
fn model() -> RwSignal<Vec<Item>> {
    signal(vec![
        Item {
            id: 101,
            name: "Bell",
            qty: 20,
        },
        Item {
            id: 104,
            name: "Chair",
            qty: 9,
        },
        Item {
            id: 102,
            name: "Book",
            qty: 11,
        },
        Item {
            id: 103,
            name: "Phone",
            qty: 100,
        },
    ])
}
#[test]
fn typed_sort_filter_reload_and_accessible_cells() {
    let rows = model();
    let selected = signal(None);
    let minimum = signal(0);
    let mut ui = TestApp::builder().mount(|| {
        table(rows, |r| r.id)
            .columns([
                Column::text("Item", |r: &Item| r.name),
                Column::computed("Quantity", |r: &Item| format!("{} units", r.qty))
                    .sort_by(|a, b| a.qty.cmp(&b.qty)),
            ])
            .selected(selected)
            .filter(move |row| row.qty >= minimum.get())
            .accessible_label("Stock")
    });
    let identity = ui.row("Bell").resolve().id;
    ui.row("Bell").cell("20 units").click();
    assert_eq!(selected.get(), Some(101));
    ui.by_role(Role::ColumnHeader).name("Quantity").click();
    assert!(ui.row("Chair").bounds().y0 < ui.row("Book").bounds().y0);
    assert_eq!(ui.row("Bell").resolve().id, identity);
    ui.row("Bell").expect_selected();
    minimum.set(30);
    ui.row("Bell").expect_hidden();
    assert_eq!(selected.get(), Some(101));
    minimum.set(0);
    rows.update(|v| v.reverse());
    ui.row("Bell").expect_selected();
    ui.row("Book").perform(Action::Click);
    assert_eq!(selected.get(), Some(102));
    rows.update(|v| v.retain(|r| r.id != 102));
    ui.row("Book").expect_hidden();
    assert_eq!(selected.get(), None);
    assert_eq!(rows.with(|rows| rows[0].id), 103);
    ui.assert_accessible();
}

#[test]
fn typed_list_supports_range_and_multi_selection_by_identity() {
    let rows = model();
    let selected = signal(Vec::new());
    let chosen = move || selected.with(|keys| keys.iter().copied().collect::<HashSet<_>>());
    let mut ui = TestApp::builder().mount(|| {
        list(rows, |r| r.id)
            .label(|r| r.name)
            .selected_many(selected)
    });
    let p = |ui: &mut TestApp, n: &str| ui.by_role(Role::ListBoxOption).name(n).bounds().center();
    ui.by_role(Role::ListBoxOption).name("Chair").click();
    let end = p(&mut ui, "Phone");
    ui.click_at_with_modifiers(end, Modifiers::SHIFT);
    assert_eq!(chosen(), HashSet::from([104, 102, 103]));
    let remove = p(&mut ui, "Book");
    ui.click_at_with_modifiers(remove, Modifiers::CTRL);
    assert_eq!(chosen(), HashSet::from([104, 103]));
    rows.update(|items| items.reverse());
    ui.by_role(Role::ListBoxOption)
        .name("Chair")
        .expect_selected();
    rows.update(|items| items.retain(|r| r.id != 104));
    ui.pump_frame();
    assert_eq!(chosen(), HashSet::from([103]));
    ui.press_key(Key::Home, Modifiers::empty());
    assert_eq!(chosen(), HashSet::from([103]));
}

#[test]
fn typed_picker_opens_by_keyboard_and_selects_a_key() {
    let rows = model();
    let selected = signal(Some(101));
    let mut ui = TestApp::builder().size(360, 320).mount(|| {
        col![
            select(rows, |r| r.id)
                .label(|r| r.name)
                .selected(selected)
                .accessible_label("Product")
        ]
    });
    ui.press_key(Key::Tab, Modifiers::empty());
    ui.press_key(Key::Enter, Modifiers::empty());
    assert!(ui.has_open_popups());
    ui.press_key(Key::Down, Modifiers::empty());
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(selected.get(), Some(104));
    assert!(!ui.has_open_popups());
    rows.update(|r| r.reverse());
    ui.by_role(Role::ComboBox)
        .name("Product")
        .expect_value("Chair");
    ui.by_role(Role::ComboBox)
        .name("Product")
        .perform(Action::Expand);
    ui.by_role(Role::ListBoxOption).name("Phone").click();
    assert_eq!(selected.get(), Some(103));
    rows.update(|r| r.clear());
    ui.pump_frame();
    // A chosen key stays when its item goes (ROADMAP O04).
    assert_eq!(selected.get(), Some(103));
}

#[test]
#[should_panic(expected = "duplicate item key")]
fn duplicate_keys_fail_even_when_filtered() {
    let mut rows = vec![(8, "Keep"), (8, "Hidden")];
    let _ = TestApp::builder()
        .mount(|| list(signal(std::mem::take(&mut rows)), |r| r.0).filter(|r| r.1 == "Keep"));
}

#[test]
fn large_tables_only_mount_visible_interactive_cells() {
    let rows = signal((0..100_000u32).collect::<Vec<_>>());
    let selected = signal(None);
    let picked = signal(None);
    let keys = Rc::new(Cell::new(0));
    let count = keys.clone();
    let mounted = Rc::new(Cell::new(0));
    let seen = mounted.clone();
    let mut ui = TestApp::builder().size(460, 165).mount(|| {
        table(rows, move |r| {
            count.set(count.get() + 1);
            *r
        })
        .columns([
            Column::computed("Item", |r: &u32| r.to_string()),
            Column::view("Action", move |r: Row<u32>| {
                seen.set(seen.get() + 1);
                let r = r.with(|r| *r);
                button(format!("Pick {r}")).on_click(move || picked.set(Some(r)))
            }),
        ])
        .selected(selected)
    });
    assert_eq!(keys.get(), 100_000);
    let initial = mounted.get();
    assert!((4..=5).contains(&initial));
    ui.button("Pick 1").click();
    assert_eq!(picked.get(), Some(1));
    assert_eq!(selected.get(), None);
    for i in 0..50 {
        selected.set(Some(i));
        ui.pump_frame();
    }
    assert_eq!(keys.get(), 100_000);
    assert_eq!(mounted.get(), initial);
    ui.wheel_at(Point::new(50., 80.), 0., -10.);
    ui.button("Pick 1").expect_hidden();
    assert!(mounted.get() <= 2 * initial);
    assert!(ui.smoke_capture().node_count < 10);
}

#[test]
fn data_controls_expose_accessible_options_rows_and_cells() {
    let selected = signal(None::<String>);
    let mut ui = TestApp::builder().mount(|| {
        list(
            signal(vec!["Alpha".to_owned(), "Beta".to_owned()]),
            String::clone,
        )
        .label(|s| s)
        .selected(selected)
    });
    ui.by_role(Role::ListBoxOption)
        .name("Beta")
        .perform(Action::Click);
    assert_eq!(selected.get().as_deref(), Some("Beta"));
    ui.by_role(Role::ListBoxOption)
        .name("Beta")
        .expect_selected();

    let rows = signal(vec![("Alpha", 60), ("Beta", 20)]);
    let chosen = signal(None);
    let mut ui = TestApp::builder().mount(|| {
        table(rows, |r| r.0)
            .columns([
                Column::text("Name", |r: &(&str, u32)| r.0),
                Column::number("Cost", |r: &(&str, u32)| r.1),
            ])
            .selected(chosen)
    });
    let before = ui.row("Alpha").resolve().id;
    ui.by_role(Role::ColumnHeader)
        .name("Cost")
        .perform(Action::Click);
    assert!(ui.row("Beta").bounds().y0 < ui.row("Alpha").bounds().y0);
    assert_eq!(before, ui.row("Alpha").resolve().id);
    ui.row("Alpha").cell("60").perform(Action::Click);
    assert_eq!(chosen.get(), Some("Alpha"));

    let choice = signal(Some("beta".to_owned()));
    let mut ui = TestApp::builder().mount(|| {
        col![
            select_of(signal(vec!["alpha".to_owned(), "beta".to_owned()]))
                .format_label(|s| s.to_uppercase())
                .selected(choice)
        ]
    });
    ui.by_role(Role::ComboBox).expect_value("BETA");
    ui.by_role(Role::ComboBox).perform(Action::Expand);
    assert!(ui.has_open_popups());
}

#[test]
fn custom_rows_remain_actionable_after_reorder_and_scroll() {
    let rows = model();
    let selected = signal(None);
    let clicked = signal(0);
    let mut ui = TestApp::builder().mount(|| {
        list(rows, |r| r.id)
            .label(|r| r.name)
            .item(move |item| {
                let name = move || item.with(|item| item.name.to_owned());
                row![
                    text(name()),
                    spacer(),
                    button(format!("Choose {}", name()))
                        .on_click(move || clicked.set(item.with(|item| item.id)))
                ]
            })
            .selected(selected)
            .accessible_label("Stock")
    });
    ui.button("Choose Bell").click();
    assert_eq!(clicked.get(), 101);
    assert_eq!(selected.get(), None);
    rows.update(|v| v.reverse());
    ui.button("Choose Phone").click();
    assert_eq!(clicked.get(), 103);
    assert_eq!(selected.get(), None);
    ui.assert_accessible();
}
