//! A press on a row that can be moved is still a click: check boxes, double
//! clicks and drags do what they do on rows that cannot.
#![cfg(feature = "headless")]
use sagui::{
    core::accesskit::Role,
    core::event::{Event, Modifiers, MouseButton},
    headless::TestApp,
    prelude::*,
};
use std::{cell::Cell, collections::HashSet, rc::Rc};

type Set = RwSignal<HashSet<usize>>;

#[derive(Clone)]
struct Item(usize, String);

/// R0 to R3.
fn four() -> RwSignal<Vec<Item>> {
    signal((0..4).map(|i| Item(i, format!("R{i}"))).collect())
}

fn set(of: &[usize]) -> HashSet<usize> {
    of.iter().copied().collect()
}

#[test]
fn a_click_on_a_ticked_row_unticks_it() {
    let picked: Set = signal(set(&[0, 1, 2]));
    let mut ui = TestApp::builder().mount(move || {
        list(four(), |i: &Item| i.0)
            .label(|i| &i.1)
            .selected_many(picked)
            .checkboxes()
            .on_reorder(|_| {})
    });
    ui.by_role(Role::ListBoxOption).name("R1").click();
    assert_eq!(picked.get(), set(&[0, 2]));
}

#[test]
fn a_click_on_a_ticked_table_row_unticks_it() {
    let picked: Set = signal(set(&[0, 1, 2]));
    let mut ui = TestApp::builder().mount(move || {
        table(four(), |i: &Item| i.0)
            .columns([Column::check(), Column::text("Name", |i: &Item| &i.1)])
            .selected_many(picked)
            .on_reorder(|_| {})
    });
    let at = ui.row("R1").cell("R1").center();
    ui.click_at(at);
    let with = picked.get();

    let plain: Set = signal(set(&[0, 1, 2]));
    let mut ui = TestApp::builder().mount(move || {
        table(four(), |i: &Item| i.0)
            .columns([Column::check(), Column::text("Name", |i: &Item| &i.1)])
            .selected_many(plain)
    });
    let at = ui.row("R1").cell("R1").center();
    ui.click_at(at);
    assert_eq!(with, plain.get());
}

#[test]
fn a_click_on_a_selected_tree_node_with_check_boxes() {
    let run = |movable: bool| {
        let picked: Set = signal(set(&[0, 1, 2]));
        let checks = signal(CheckSet::default());
        let mut ui = TestApp::builder().mount(move || {
            let tree = tree(four(), |i: &Item| i.0)
                .label(|i| &i.1)
                .checkboxes()
                .checked(checks)
                .selected_many(picked);
            if movable {
                tree.on_reorder(|_| {})
            } else {
                tree
            }
        });
        let at = ui.tree_item("R1").center();
        ui.click_at(at);
        let mut ticked: Vec<usize> = checks.get().checked().copied().collect();
        ticked.sort_unstable();
        (picked.get(), ticked)
    };
    assert_eq!(run(true), run(false));
}

/// Activations of one double click on an already selected row.
fn activations(kind: &str, movable: bool) -> usize {
    let count = Rc::new(Cell::new(0));
    let seen = count.clone();
    let picked: Set = signal(set(&[1, 2]));
    let on = move || seen.set(seen.get() + 1);
    let mut ui = match kind {
        "list" => TestApp::builder().mount(move || {
            let view = list(four(), |i: &Item| i.0)
                .label(|i| &i.1)
                .selected_many(picked)
                .on_activate(move |_| on());
            if movable {
                view.on_reorder(|_| {})
            } else {
                view
            }
        }),
        "table" => TestApp::builder().mount(move || {
            let view = table(four(), |i: &Item| i.0)
                .columns([Column::text("Name", |i: &Item| &i.1)])
                .selected_many(picked)
                .on_activate(move |_| on());
            if movable {
                view.on_reorder(|_| {})
            } else {
                view
            }
        }),
        _ => TestApp::builder().mount(move || {
            let view = tree(four(), |i: &Item| i.0)
                .label(|i| &i.1)
                .selected_many(picked)
                .on_activate(move |_| on());
            if movable {
                view.on_reorder(|_| {})
            } else {
                view
            }
        }),
    };
    let at = match kind {
        "list" => ui.by_role(Role::ListBoxOption).name("R1").center(),
        "table" => ui.row("R1").cell("R1").center(),
        _ => ui.tree_item("R1").center(),
    };
    ui.double_click_at(at);
    count.get()
}

#[test]
fn a_double_click_on_a_selected_row_activates_once() {
    for kind in ["list", "table", "tree"] {
        assert_eq!(activations(kind, false), 1, "{kind}");
        assert_eq!(activations(kind, true), 1, "{kind}");
    }
}

#[test]
fn a_drag_from_the_second_press_does_not_activate() {
    let count = Rc::new(Cell::new(0));
    let seen = count.clone();
    let moves = Rc::new(Cell::new(0));
    let moved = moves.clone();
    let mut ui = TestApp::builder().mount(move || {
        list(four(), |i: &Item| i.0)
            .label(|i| &i.1)
            .on_activate(move |_| seen.set(seen.get() + 1))
            .on_reorder(move |_| moved.set(moved.get() + 1))
    });
    let from = ui.by_role(Role::ListBoxOption).name("R0").center();
    let to = ui.by_role(Role::ListBoxOption).name("R3").center();
    ui.click_at(from);
    ui.dispatch(Event::PointerDown {
        pos: from,
        button: MouseButton::Left,
        click_count: 2,
        modifiers: Modifiers::empty(),
    });
    ui.move_to(to);
    ui.release_at(to);
    assert_eq!((count.get(), moves.get()), (0, 1));
}

#[test]
fn a_drag_changes_no_tick() {
    for kind in ["list", "table", "tree"] {
        let picked: Set = signal(set(&[0, 1]));
        let checks = signal(CheckSet::default());
        let moves = Rc::new(Cell::new(0));
        let moved = moves.clone();
        let on = move || moved.set(moved.get() + 1);
        let mut ui = match kind {
            "list" => TestApp::builder().mount(move || {
                list(four(), |i: &Item| i.0)
                    .label(|i| &i.1)
                    .selected_many(picked)
                    .checkboxes()
                    .on_reorder(move |_| on())
            }),
            "table" => TestApp::builder().mount(move || {
                table(four(), |i: &Item| i.0)
                    .columns([Column::check(), Column::text("Name", |i: &Item| &i.1)])
                    .selected_many(picked)
                    .on_reorder(move |_| on())
            }),
            _ => TestApp::builder().mount(move || {
                tree(four(), |i: &Item| i.0)
                    .label(|i| &i.1)
                    .checked(checks)
                    .toggle_on_label_click()
                    .on_reorder(move |_| on())
            }),
        };
        let at = |ui: &mut TestApp, name: &str| match kind {
            "list" => ui.by_role(Role::ListBoxOption).name(name).center(),
            "table" => ui.row(name).cell(name).center(),
            _ => ui.tree_item(name).center(),
        };
        let (from, to) = (at(&mut ui, "R3"), at(&mut ui, "R0"));
        ui.drag(from, to);
        assert_eq!(moves.get(), 1, "{kind}");
        assert_eq!(picked.get(), set(&[0, 1]), "{kind}");
        assert_eq!(checks.get().checked().count(), 0, "{kind}");
    }
}
