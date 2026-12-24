//! Reordering where the rows are not simply the application's list: groups, a
//! remote source, children loaded late, and rows still sliding into place.
#![cfg(feature = "headless")]
use sagui::{
    core::accesskit::{Live, Role},
    headless::TestHarness,
    prelude::*,
};
use std::{cell::RefCell, collections::HashSet, rc::Rc, time::Duration};

#[derive(Clone)]
struct Task {
    name: &'static str,
    state: &'static str,
}

type Moves = Rc<RefCell<Vec<Reorder<&'static str>>>>;

fn said(ui: &mut TestHarness, start: &str) -> bool {
    let tree = ui.accessibility_tree();
    tree.nodes.iter().any(|(_, node)| {
        node.live() == Some(Live::Polite) && node.label().is_some_and(|l| l.starts_with(start))
    })
}

fn moved(moved: &[&'static str], target: &'static str, edge: DropEdge) -> Reorder<&'static str> {
    Reorder {
        moved: moved.to_vec(),
        target,
        edge,
    }
}

fn tasks() -> RwSignal<Vec<Task>> {
    signal(
        [
            ("Ada", "Open"),
            ("Bob", "Open"),
            ("Cyd", "Done"),
            ("Dee", "Done"),
        ]
        .map(|(name, state)| Task { name, state })
        .to_vec(),
    )
}

/// What an application does with a drop in a grouped view: the item takes the
/// target's group, and its place next to it.
fn regroup(rows: RwSignal<Vec<Task>>, m: &Reorder<&'static str>) {
    rows.update(|rows| {
        let state = rows.iter().find(|t| t.name == m.target).unwrap().state;
        for t in rows.iter_mut() {
            if m.moved.contains(&t.name) {
                t.state = state;
            }
        }
        m.apply(rows, |t| t.name);
    });
}

fn states(rows: RwSignal<Vec<Task>>) -> String {
    rows.get()
        .iter()
        .map(|t| format!("{}:{}", t.name, &t.state[..1]))
        .collect::<Vec<_>>()
        .join(" ")
}

/// A grouped table and a grouped list of the same tasks.
fn grouped(table_not_list: bool, apply: bool) -> (TestHarness, RwSignal<Vec<Task>>, Moves) {
    let rows = tasks();
    let moves = Moves::default();
    let seen = moves.clone();
    let report = move |m: Reorder<&'static str>| {
        seen.borrow_mut().push(m.clone());
        if apply {
            regroup(rows, &m);
        }
    };
    let ui = if table_not_list {
        let view = table(rows, |t: &Task| t.name)
            .columns([Column::text("Name", |t: &Task| t.name)])
            .group_by(|t| t.state.to_owned())
            .on_reorder(report)
            .reorder_in_any_view(true);
        TestHarness::new(view).with_size(300.0, 400.0)
    } else {
        let view = list(rows, |t: &Task| t.name)
            .format_label(|t| t.name.to_owned())
            .group_by(|t| t.state)
            .on_reorder(report)
            .reorder_in_any_view(true);
        TestHarness::new(view).with_size(300.0, 400.0)
    };
    (ui, rows, moves)
}

fn role(table: bool) -> Role {
    if table {
        Role::GridCell
    } else {
        Role::ListBoxOption
    }
}

#[test]
fn a_drop_into_another_group_names_a_row_of_that_group() {
    for table in [true, false] {
        let (mut ui, rows, moves) = grouped(table, true);
        let from = ui.by_role(role(table)).name("Ada").center();
        let to = ui.by_role(role(table)).name("Cyd").center() + (0.0, 6.0);
        ui.drag(from, to);
        assert_eq!(
            *moves.borrow(),
            [moved(&["Ada"], "Cyd", DropEdge::After)],
            "{table}"
        );
        assert_eq!(states(rows), "Bob:O Cyd:D Ada:D Dee:D", "{table}");
        assert!(said(&mut ui, "Moved Ada to position 3 of 4"), "{table}");
    }
}

#[test]
fn the_edge_between_two_groups_can_be_crossed_without_passing_a_row() {
    for table in [true, false] {
        // The last open task to the head of the done ones: the order of all the
        // rows stays, only the group changes.
        let (mut ui, rows, moves) = grouped(table, true);
        let from = ui.by_role(role(table)).name("Bob").center();
        let to = ui.by_role(role(table)).name("Cyd").center() + (0.0, -6.0);
        ui.drag(from, to);
        assert_eq!(
            *moves.borrow(),
            [moved(&["Bob"], "Cyd", DropEdge::Before)],
            "{table}"
        );
        assert_eq!(states(rows), "Ada:O Bob:D Cyd:D Dee:D", "{table}");
        assert!(said(&mut ui, "Moved Bob to position 2 of 4"), "{table}");
    }
}

#[test]
fn a_change_of_group_that_is_ignored_is_not_announced() {
    for table in [true, false] {
        let (mut ui, rows, moves) = grouped(table, false);
        let from = ui.by_role(role(table)).name("Bob").center();
        let to = ui.by_role(role(table)).name("Cyd").center() + (0.0, -6.0);
        ui.drag(from, to);
        assert_eq!(moves.borrow().len(), 1, "{table}");
        rows.update(|rows| rows[3].name = "Eve");
        ui.by_role(role(table)).name("Eve").center();
        assert!(!said(&mut ui, "Moved"), "{table}");
    }
}

fn page() -> Vec<Task> {
    ["Ada", "Bob", "Cyd", "Dee"]
        .map(|name| Task { name, state: "" })
        .to_vec()
}

#[test]
fn a_remote_source_reports_loaded_rows_when_asked_to() {
    for table_not_list in [true, false] {
        for any in [false, true] {
            let moves = Moves::default();
            let seen = moves.clone();
            // Ten thousand rows, of which the first four are loaded.
            let source = remote(|query, reply: Reply<Task>| {
                if query.offset == 0 {
                    reply.page_of(page(), 10_000);
                }
            })
            .page_size(4);
            let report = move |m| seen.borrow_mut().push(m);
            let mut ui = if table_not_list {
                let view = table(source, |t: &Task| t.name)
                    .columns([Column::text("Name", |t: &Task| t.name)])
                    .on_reorder(report)
                    .reorder_in_any_view(any);
                TestHarness::new(view).with_size(300.0, 400.0)
            } else {
                let view = list(source, |t: &Task| t.name)
                    .format_label(|t| t.name.to_owned())
                    .on_reorder(report)
                    .reorder_in_any_view(any);
                TestHarness::new(view).with_size(300.0, 400.0)
            };
            ui.run_until_idle();
            let ada = ui.by_role(role(table_not_list)).name("Ada").center();
            let cyd = ui.by_role(role(table_not_list)).name("Cyd").center();
            let dee = ui.by_role(role(table_not_list)).name("Dee").center();
            ui.drag(ada, cyd + (0.0, 6.0));
            // A row still on its way has no key to name.
            ui.advance_time(Duration::from_secs(1));
            ui.drag(ada, dee + (0.0, f64::from(dee.y - cyd.y)));
            let expected: &[_] = if any {
                &[moved(&["Ada"], "Cyd", DropEdge::After)]
            } else {
                &[]
            };
            assert_eq!(*moves.borrow(), expected, "{table_not_list} {any}");
            assert!(!said(&mut ui, "Moved"));
        }
    }
}

#[derive(Clone)]
struct Node(&'static str, Vec<Node>);

#[test]
fn children_loaded_late_are_reported_by_their_keys() {
    let nodes = signal(vec![Node("Cloud", vec![]), Node("Todo", vec![])]);
    let moves = Moves::default();
    let seen = moves.clone();
    let view = tree(nodes, |n: &Node| n.0)
        .children(|n| &n.1)
        .label(|n| n.0)
        .lazy(
            |n| n.0 == "Cloud" || n.0 == "Far",
            |key, load| {
                // `Far` is never answered.
                if *key == "Cloud" {
                    load.complete(vec![
                        Node("One", vec![]),
                        Node("Two", vec![]),
                        Node("Far", vec![]),
                    ]);
                } else {
                    std::mem::forget(load);
                }
            },
        )
        .on_reorder(move |m| seen.borrow_mut().push(m));
    let mut ui = TestHarness::new(view).with_size(300.0, 400.0);
    ui.tree_item("Cloud").expand();
    let at = |ui: &mut TestHarness, name: &str| ui.by_role(Role::TreeItem).name(name).center();
    let drag = |ui: &mut TestHarness, from: &str, to: &str, dy: f64| {
        ui.advance_time(Duration::from_secs(1));
        let from = at(ui, from);
        let to = at(ui, to) + (0.0, dy);
        ui.drag(from, to);
    };
    // Among the loaded ones.
    drag(&mut ui, "Two", "One", -11.0);
    assert_eq!(
        moves.borrow().last(),
        Some(&moved(&["Two"], "One", DropEdge::Before))
    );
    assert!(!said(&mut ui, "Moved"), "the loader was not told");
    // Into a branch not opened yet.
    drag(&mut ui, "Todo", "Far", 0.0);
    assert_eq!(
        moves.borrow().last(),
        Some(&moved(&["Todo"], "Far", DropEdge::Into))
    );
    // The row that says it is loading is no place to drop.
    ui.tree_item("Far").expand();
    let count = moves.borrow().len();
    ui.advance_time(Duration::from_secs(1));
    let todo = at(&mut ui, "Todo");
    let far = at(&mut ui, "Far");
    ui.drag(todo, far + (0.0, todo.y - far.y - (todo.y - far.y) / 2.0));
    assert_eq!(moves.borrow().len(), count);
}

/// With motion, which tests otherwise leave out.
fn moving(view: impl View + 'static) -> sagui::headless::TestApp {
    sagui::headless::TestApp::builder()
        .size(300.0, 400.0)
        .reduced_motion(false)
        .mount(|| view)
}

/// Each widget inside an expander, used while it is still opening.
#[test]
fn rows_sliding_open_are_already_where_they_will_be() {
    for kind in ["list", "table", "tree"] {
        let open = signal(false);
        let rows = signal(vec!["Ada", "Bob", "Cyd", "Dee"]);
        let chosen = signal(HashSet::new());
        let moves = Moves::default();
        let seen = moves.clone();
        let report = move |m: Reorder<&'static str>| {
            seen.borrow_mut().push(m.clone());
            rows.update(|r| {
                m.apply(r, |s| *s);
            });
        };
        let key = |s: &&'static str| *s;
        let mut ui = match kind {
            "list" => moving(expander(
                "Rows",
                open,
                list(rows, key)
                    .label(|s| s)
                    .on_reorder(report)
                    .height(160.0),
            )),
            "table" => moving(expander(
                "Rows",
                open,
                table(rows, key)
                    .columns([Column::text("Name", |s: &&'static str| *s)])
                    .on_reorder(report)
                    .height(200.0),
            )),
            _ => moving(expander(
                "Rows",
                open,
                tree(rows, key)
                    .label(|s| s)
                    .selected_many(chosen)
                    .on_reorder(report)
                    .height(160.0),
            )),
        };
        let role = match kind {
            "list" => Role::ListBoxOption,
            "table" => Role::GridCell,
            _ => Role::TreeItem,
        };
        open.set(true);
        ui.advance_time(Duration::from_millis(16));
        let early = ui.by_role(role).name("Ada").center();
        assert!(ui.is_animating(), "{kind}");
        let cyd = ui.by_role(role).name("Cyd").center();
        ui.drag(early, cyd + (0.0, 6.0));
        assert_eq!(rows.get(), ["Bob", "Cyd", "Ada", "Dee"], "{kind}");
        // Again from the keyboard, then where the rows end up.
        ui.press_key(Key::Down, Modifiers::ALT);
        assert_eq!(rows.get(), ["Bob", "Cyd", "Dee", "Ada"], "{kind}");
        ui.run_until_idle();
        ui.advance_time(Duration::from_secs(1));
        assert_eq!(
            ui.by_role(role).name("Bob").center().y,
            early.y,
            "{kind}: the target was the final layout"
        );
    }
}
