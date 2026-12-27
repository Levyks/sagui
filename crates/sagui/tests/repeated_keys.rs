//! Rows with the same key: a mistake of the application, or of a server, that
//! hides no row and ends no program.
#![cfg(feature = "headless")]
use sagui::{
    core::accesskit::Role,
    headless::{TestApp, TestBuilder},
    prelude::*,
};
use std::{cell::RefCell, collections::HashSet, rc::Rc};

type Item = (u32, &'static str);

fn items() -> RwSignal<Vec<Item>> {
    signal(vec![
        (1, "Ada"),
        (7, "Bob"),
        (7, "Cyd"),
        (2, "Dee"),
        (7, "Eve"),
    ])
}

fn builder() -> TestBuilder {
    TestApp::builder().size(400, 400).allow_repeated_keys()
}

/// The names of the chosen rows.
fn chosen(ui: &TestApp, role: Role) -> Vec<String> {
    let nodes = ui.semantics();
    let rows = nodes.iter().filter(|n| n.node.role() == role);
    rows.filter(|n| n.node.is_selected() == Some(true))
        .map(|n| n.name().to_owned())
        .collect()
}

fn all_drawn(ui: &TestApp, names: &[&str]) {
    let drawn = ui.drawn_texts();
    let shown: Vec<_> = drawn.iter().filter(|t| names.contains(*t)).collect();
    assert_eq!(shown.len(), names.len(), "{drawn:?}");
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "sagui: rows 1 and 2 of the list have the same key (crates")]
fn a_test_fails_and_says_where() {
    let rows = items();
    TestApp::builder().mount(|| list(rows, |r| r.0).label(|r: &Item| r.1));
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "rows 0 and 2 of the table have the same key")]
fn a_test_fails_when_it_happens_later() {
    let rows = signal(vec![(1u32, "Ada"), (2, "Bob")]);
    let mut ui = TestApp::builder()
        .mount(|| table(rows, |r| r.0).columns([Column::text("Name", |r: &Item| r.1)]));
    rows.update(|r| r.push((1, "Cyd")));
    ui.pump_frame();
}

#[test]
fn a_list_shows_and_updates_every_row() {
    let rows = items();
    let one = signal(None::<u32>);
    let live = Rc::new(RefCell::new(Vec::new()));
    let seen = live.clone();
    let activated = signal(None::<u32>);
    let mut ui = builder().mount(|| {
        list(rows, |r| r.0)
            .label(|r: &Item| r.1)
            .item(move |row| {
                let seen = seen.clone();
                let name = row.with(|r| r.1);
                seen.borrow_mut().push(name);
                on_cleanup(move || seen.borrow_mut().retain(|n| *n != name));
                label(move || row.with(|r| r.1.to_owned()))
            })
            .on_activate(move |key| activated.set(Some(*key)))
            .selected(one)
    });
    all_drawn(&ui, &["Ada", "Bob", "Cyd", "Dee", "Eve"]);
    ui.by_role(Role::ListBoxOption).name("Cyd").click();
    assert_eq!(one.get(), Some(7));
    assert_eq!(chosen(&ui, Role::ListBoxOption), ["Bob", "Cyd", "Eve"]);
    // The keyboard goes on from the row that was pressed, not from the first.
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(activated.get(), Some(7));
    ui.press_key(Key::Down, Modifiers::empty());
    assert_eq!(one.get(), Some(2));

    rows.update(|r| r[2].1 = "Cyan");
    ui.pump_frame();
    all_drawn(&ui, &["Ada", "Bob", "Cyan", "Dee", "Eve"]);
    assert_eq!(live.borrow().len(), 5, "no view was built again");
    rows.update(|r| r.retain(|r| r.0 != 7 || r.1 == "Bob"));
    ui.pump_frame();
    all_drawn(&ui, &["Ada", "Bob", "Dee"]);
    assert_eq!(live.borrow().len(), 3, "{:?}", live.borrow());
    drop(ui);
    assert!(live.borrow().is_empty());
}

#[test]
fn a_filter_and_a_sort_see_every_row() {
    let rows = signal(vec![(8u32, "Keep"), (8, "Hidden"), (8, "Also")]);
    let shown = signal(0);
    let state = table_state();
    let mut ui = builder().mount(|| {
        table(rows, |r| r.0)
            .columns([Column::text("Name", |r: &Item| r.1)])
            .filter(|r: &Item| r.1 != "Hidden")
            .shown_into(shown)
            .state(state)
    });
    assert_eq!(shown.get(), 2);
    state.set_sort(vec![Sort::new("Name")]);
    ui.pump_frame();
    let texts = ui.drawn_texts();
    let at = |name| texts.iter().position(|t| *t == name).unwrap();
    assert!(at("Also") < at("Keep"));
}

#[test]
fn a_table_chooses_all_rows_of_a_key_once() {
    let rows = signal(vec![
        ("x".to_owned(), "Ada"),
        ("y".to_owned(), "Bob"),
        ("x".to_owned(), "Cyd"),
    ]);
    let many = signal(Vec::<String>::new());
    let mut ui = builder().mount(|| {
        table(rows, |r| r.0.clone())
            .columns([Column::text("Name", |r: &(String, &'static str)| r.1)])
            .selected_many(many)
    });
    ui.by_text("Cyd").click();
    assert_eq!(many.get(), ["x"]);
    assert_eq!(chosen(&ui, Role::Row), ["Ada", "Cyd"]);
    ui.press_key(Key::Char('a'), Modifiers::CTRL);
    let mut all = many.get();
    all.sort();
    assert_eq!(all, ["x", "y"]);
    // The first goes, and with it the mistake.
    rows.update(|r| {
        r.remove(0);
    });
    ui.pump_frame();
    all_drawn(&ui, &["Bob", "Cyd"]);
    assert_eq!(many.get().len(), 2);
}

#[test]
fn a_select_offers_every_row() {
    let rows = items();
    let value = signal(None::<u32>);
    let mut ui = builder().mount(|| {
        select(rows, |r| r.0)
            .label(|r: &Item| r.1)
            .field_label("Who")
            .selected(value)
    });
    ui.by_role(Role::ComboBox).click();
    ui.by_role(Role::ListBoxOption).expect_count(5);
    ui.by_role(Role::ListBoxOption).name("Eve").click();
    assert_eq!(value.get(), Some(7));
}

struct Node(u32, &'static str, Vec<Node>);

#[test]
fn a_tree_shows_opens_and_checks_every_item_of_a_key() {
    let leaf = |key, name| Node(key, name, Vec::new());
    let nodes = signal(vec![
        Node(1, "One", vec![leaf(5, "Five"), leaf(6, "Six")]),
        Node(
            2,
            "Two",
            vec![leaf(5, "Fifth"), Node(1, "Inner", vec![leaf(9, "Nine")])],
        ),
    ]);
    let open = signal(HashSet::from([1, 2]));
    let checks = signal(CheckSet::default());
    let picked = signal(None::<u32>);
    let mut ui = builder().mount(|| {
        tree(nodes, |n| n.0)
            .label(|n: &Node| n.1)
            .children(|n| &n.2)
            .expanded(open)
            .checked(checks)
            .selected(picked)
    });
    let names = ["One", "Five", "Six", "Two", "Fifth", "Inner", "Nine"];
    all_drawn(&ui, &names);
    ui.by_role(Role::TreeItem).name("Fifth").click();
    assert_eq!(picked.get(), Some(5));
    assert_eq!(chosen(&ui, Role::TreeItem), ["Five", "Fifth"]);
    ui.press_key(Key::Space, Modifiers::empty());
    ui.by_role(Role::TreeItem).name("Fifth").expect_checked();
    ui.by_role(Role::TreeItem).name("Five").expect_checked();
    ui.by_role(Role::TreeItem).name("One").expect_mixed();
    // It settles, though two items with one key have different marks.
    ui.run_until_idle();
    nodes.update(|n| n[0].2.clear());
    ui.pump_frame();
    all_drawn(&ui, &["One", "Two", "Fifth", "Inner", "Nine"]);
}

#[test]
fn an_item_loaded_inside_itself_ends_there() {
    let nodes = signal(vec![Node(1, "Outer", Vec::new())]);
    let open = signal(HashSet::<u32>::new());
    let asked = Rc::new(RefCell::new(Vec::new()));
    let calls = asked.clone();
    let mut ui = builder().mount(|| {
        tree(nodes, |n| n.0)
            .label(|n: &Node| n.1)
            .expanded(open)
            .lazy(
                |n| n.0 < 3,
                move |key, load| calls.borrow_mut().push((*key, load)),
            )
    });
    open.set(HashSet::from([1, 2]));
    ui.pump_frame();
    let (key, load) = asked.borrow_mut().pop().unwrap();
    assert_eq!(key, 1);
    assert!(load.complete(vec![Node(2, "Middle", Vec::new())]));
    ui.run_until_idle();
    let (key, load) = asked.borrow_mut().pop().unwrap();
    assert_eq!(key, 2);
    assert!(load.complete(vec![Node(1, "Inside", Vec::new())]));
    ui.run_until_idle();
    all_drawn(&ui, &["Outer", "Middle", "Inside"]);
    assert!(asked.borrow().is_empty());
}

#[test]
fn virtual_lists_show_every_row() {
    let rows = items();
    let mut ui = builder().mount(|| {
        virtual_list(rows, |row| {
            label(move || row.with(|r: &Item| r.1.to_owned()))
        })
        .key(|r: &Item| r.0)
    });
    all_drawn(&ui, &["Ada", "Bob", "Cyd", "Dee", "Eve"]);
    rows.update(|r| r.swap(1, 2));
    ui.pump_frame();
    all_drawn(&ui, &["Ada", "Bob", "Cyd", "Dee", "Eve"]);

    let mut ui = builder()
        .mount(|| virtual_list(4usize, |i| label(format!("Line {i}"))).key(|i: &usize| i % 2));
    ui.pump_frame();
    let lines = ["Line 0", "Line 1", "Line 2", "Line 3"];
    all_drawn(&ui, &lines);
    let runs = ui.text_runs();
    let tops: HashSet<i64> = runs.iter().map(|run| run.bounds.y0 as i64).collect();
    assert_eq!(tops.len(), 4, "each has a place of its own");
}

#[test]
fn keyed_rows_keep_their_views() {
    let rows = items();
    let built = Rc::new(RefCell::new(0));
    let count = built.clone();
    let gone = Rc::new(RefCell::new(0));
    let left = gone.clone();
    let mut ui = builder().mount(|| {
        for_each_keyed(
            rows,
            |r| r.0,
            move |index, row| {
                *count.borrow_mut() += 1;
                let left = left.clone();
                on_cleanup(move || *left.borrow_mut() += 1);
                label(move || format!("{} {}", index.get(), row.get().1))
            },
        )
    });
    all_drawn(&ui, &["0 Ada", "1 Bob", "2 Cyd", "3 Dee", "4 Eve"]);
    rows.update(|r| r[4].1 = "Eva");
    ui.pump_frame();
    all_drawn(&ui, &["0 Ada", "1 Bob", "2 Cyd", "3 Dee", "4 Eva"]);
    assert_eq!(*built.borrow(), 5);
    rows.update(|r| {
        r.remove(1);
    });
    ui.pump_frame();
    all_drawn(&ui, &["0 Ada", "1 Cyd", "2 Dee", "3 Eva"]);
    assert_eq!((*built.borrow(), *gone.borrow()), (5, 1));
}

#[test]
fn a_row_with_a_repeated_key_does_not_move() {
    let rows = items();
    let moves = Rc::new(RefCell::new(Vec::new()));
    let seen = moves.clone();
    let mut ui = builder().mount(|| {
        list(rows, |r| r.0)
            .label(|r: &Item| r.1)
            .selected(signal(None::<u32>))
            .on_reorder(move |moved: Reorder<u32>| seen.borrow_mut().push(moved))
    });
    // Neither the row itself nor another one next to it: the key would not say
    // which of them is meant.
    for name in ["Cyd", "Dee"] {
        ui.by_role(Role::ListBoxOption).name(name).click();
        ui.press_key(Key::Up, Modifiers::ALT);
        assert!(moves.borrow().is_empty(), "{name}");
    }
    rows.update(|r| r[4].0 = 3);
    rows.update(|r| r[2].0 = 4);
    ui.pump_frame();
    ui.by_role(Role::ListBoxOption).name("Dee").click();
    ui.press_key(Key::Up, Modifiers::ALT);
    assert_eq!(moves.borrow().len(), 1);
}

/// What was said about a row is not kept for another one with its key.
#[test]
fn rows_that_never_change_are_asked_again() {
    let rows = signal(vec![(1u32, "Ada"), (1, "Bob"), (2, "Cyd")]);
    let mut ui = builder().mount(|| {
        list(rows, |r| r.0)
            .label(|r: &Item| r.1)
            .filter(|r: &Item| r.1 != "Ada")
            .immutable_rows()
    });
    all_drawn(&ui, &["Bob", "Cyd"]);
    rows.update(|r| {
        r.remove(0);
    });
    ui.pump_frame();
    all_drawn(&ui, &["Bob", "Cyd"]);
}
