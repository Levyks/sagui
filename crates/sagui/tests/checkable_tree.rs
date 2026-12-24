#![cfg(feature = "headless")]
use sagui::core::accesskit::Action;
use sagui::{headless::TestApp, prelude::*};
use std::{cell::RefCell, collections::HashSet, rc::Rc};

struct Item(u32, &'static str, Vec<Item>);
fn items() -> Vec<Item> {
    vec![
        Item(
            1,
            "Zeus NG",
            vec![
                Item(
                    2,
                    "Configuration",
                    vec![Item(3, "Write parameters", vec![]), Item(4, "Read", vec![])],
                ),
                Item(5, "Diagnostics", vec![]),
                Item(6, "Locked", vec![]),
            ],
        ),
        Item(7, "Odin F40", vec![Item(8, "Read", vec![])]),
    ]
}
fn model(items: RwSignal<Vec<Item>>) -> Tree<Item, u32> {
    tree(items, |i| i.0)
        .label(|i| i.1)
        .children(|i| &i.2)
        .disabled_if(|i| i.0 == 6)
}

#[test]
fn permission_flow() {
    let selected = signal(None);
    let checks = signal(CheckSet::default());
    let clicks = signal(0);
    let mut ui = TestApp::builder().size(460, 400).mount(|| {
        model(signal(items()))
            .selected(selected)
            .checked(checks)
            .on_check(move |_, _| clicks.update(|n| *n += 1))
    });
    ui.tree_item("Zeus NG").expand();
    ui.tree_item("Configuration").check();
    ui.tree_item("Configuration").expand();
    ui.tree_item("Write parameters").expect_checked();
    ui.tree_item("Zeus NG").expect_mixed();
    ui.tree_item("Zeus NG").check();
    ui.tree_item("Diagnostics").expect_checked();
    ui.tree_item("Locked").expect_unchecked();
    ui.tree_item("Odin F40").expect_unchecked();
    ui.tree_item("Odin F40").expand();
    ui.tree_item("Odin F40")
        .tree_item("Read")
        .expect_unchecked();
    ui.tree_item("Configuration").tree_item("Read").uncheck();
    ui.tree_item("Zeus NG").expect_mixed();
    assert_eq!(clicks.get(), 3);
    assert_eq!(selected.get(), None);
    ui.tree_item("Diagnostics").select();
    ui.tree_item("Diagnostics").perform(Action::Click);
    ui.tree_item("Diagnostics").expect_unchecked();
    assert_eq!(selected.get(), Some(5));
    ui.tree_item("Zeus NG").collapse();
    ui.tree_item("Diagnostics").expect_hidden();
    assert_eq!(checks.with(|c| c.state(&3)), CheckState::Checked);
    ui.assert_accessible();
}

#[test]
fn keyboard_and_independent_checks() {
    let selected = signal(None);
    let mut ui = TestApp::builder().mount(|| {
        model(signal(items()))
            .checkboxes()
            .selected(selected)
            .check_behavior(CheckBehavior::Independent)
    });
    for k in [Key::Tab, Key::Right, Key::Down, Key::Space] {
        ui.press_key(k, Modifiers::empty());
    }
    ui.tree_item("Configuration").expect_checked();
    ui.tree_item("Zeus NG").expect_unchecked();
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(selected.get(), Some(2));
    ui.press_key(Key::End, Modifiers::empty());
    ui.press_key(Key::Space, Modifiers::empty());
    ui.tree_item("Odin F40").expect_checked();
    ui.press_key(Key::Home, Modifiers::empty());
    ui.press_key(Key::Left, Modifiers::empty());
    ui.tree_item("Configuration").expect_hidden();
}

#[test]
fn lazy_check_survives_load_and_stale_completions_are_rejected() {
    let pending = Rc::new(RefCell::new(vec![]));
    let out = pending.clone();
    let source = signal(vec![Item(1, "Parent", vec![])]);
    let mut ui = TestApp::builder().mount(|| {
        model(source)
            .checkboxes()
            .lazy(|i| i.0 == 1, move |_, token| out.borrow_mut().push(token))
    });
    ui.tree_item("Parent").check();
    ui.tree_item("Parent").expand();
    ui.tree_item("Parent").collapse();
    let take = || pending.borrow_mut().pop().unwrap();
    assert!(!take().complete(vec![]));
    ui.tree_item("Parent").expand();
    assert!(take().fail());
    ui.tree_item("Parent").collapse();
    ui.tree_item("Parent").expand();
    assert!(take().complete(vec![Item(2, "Later", vec![])]));
    ui.tree_item("Later").expect_checked();
    ui.tree_item("Parent").collapse();
    ui.tree_item("Parent").uncheck();
    ui.tree_item("Parent").expand();
    ui.tree_item("Later").expect_unchecked();
    source.set(vec![Item(1, "Replacement", vec![])]);
    ui.pump_frame();
    let obsolete = take();
    source.set(vec![]);
    assert!(!obsolete.complete(vec![]));
}

#[test]
fn virtual_rows_mount_only_the_visible_range_and_accept_child_clicks() {
    let clicked = signal(0);
    let selected = signal(None);
    let count = Rc::new(std::cell::Cell::new(0));
    let observed = count.clone();
    let mut ui = TestApp::builder().size(360, 128).mount(|| {
        tree(signal((0..100_000u32).collect()), move |i| {
            observed.set(observed.get() + 1);
            *i
        })
        .selected(selected)
        .format_label(|i| format!("Item {i}"))
        .row(move |r| {
            row![
                text(r.label),
                spacer(),
                button(format!("Edit {}", r.key)).on_click(move || clicked.update(|n| *n += 1))
            ]
        })
    });
    assert_eq!(count.get(), 100_000);
    assert!(ui.smoke_capture().node_count < 32);
    ui.button("Edit 0").click();
    assert_eq!(clicked.get(), 1);
    assert_eq!(selected.get(), None);
    selected.set(Some(3));
    ui.pump_frame();
    assert_eq!(count.get(), 100_000);
    ui.wheel_at(Point::new(150., 30.), 0., -4.);
    ui.button("Edit 0").expect_hidden();
    assert!(ui.smoke_capture().node_count < 32);
}

#[test]
fn custom_and_non_checkable_rows() {
    let checks = signal(CheckSet::default());
    let mut ui = TestApp::builder().mount(|| {
        model(signal(items()))
            .checked(checks)
            .expanded(signal(HashSet::from([1])))
            .checkable_if(|i| i.0 != 2)
            .check_behavior(CheckBehavior::Custom)
            .on_check(move |key, on| checks.update(|c| c.set(*key, on)))
    });
    ui.tree_item("Zeus NG").check();
    assert!(
        ui.tree_item("Configuration")
            .resolve()
            .node
            .toggled()
            .is_none()
    );
    ui.tree_item("Diagnostics").expect_unchecked();
}

#[test]
fn check_before_late_load_or_clear_keeps_final_intent() {
    let pending = Rc::new(RefCell::new(None));
    let out = pending.clone();
    let mut ui = TestApp::builder().mount(|| {
        model(signal(vec![
            Item(1, "Zeus NG", vec![Item(2, "Pending", vec![])]),
            Item(3, "Odin F40", vec![]),
        ]))
        .checkboxes()
        .lazy(
            |i| i.0 == 2,
            move |_, request| *out.borrow_mut() = Some(request),
        )
    });
    ui.tree_item("Zeus NG").check();
    ui.tree_item("Zeus NG").expand();
    ui.tree_item("Pending").expand();
    assert!(
        pending
            .borrow_mut()
            .take()
            .unwrap()
            .complete(vec![Item(4, "Deep", vec![])])
    );
    ui.tree_item("Deep").expect_checked();
    ui.tree_item("Deep").uncheck();
    ui.tree_item("Zeus NG").expect_unchecked();
    ui.tree_item("Odin F40").expect_unchecked();

    let mixed = signal(true);
    let mut ui = TestApp::builder().mount(|| checkbox("Mixed", signal(true)).indeterminate(mixed));
    ui.checkbox("Mixed").check();
    ui.checkbox("Mixed").expect_checked();
}

#[test]
fn clear_while_loading_and_unmount() {
    let pending = Rc::new(RefCell::new(None));
    let out = pending.clone();
    let mut ui = TestApp::builder().mount(|| {
        model(signal(vec![
            Item(1, "Late", vec![]),
            Item(2, "Other", vec![]),
        ]))
        .checkboxes()
        .lazy(
            |_| true,
            move |_, request| *out.borrow_mut() = Some(request),
        )
    });
    ui.tree_item("Late").check();
    ui.tree_item("Late").expand();
    ui.tree_item("Late").uncheck();
    assert!(
        pending
            .borrow_mut()
            .take()
            .unwrap()
            .complete(vec![Item(3, "Deep", vec![])])
    );
    ui.tree_item("Deep").expect_unchecked();
    ui.tree_item("Other").expand();
    drop(ui);
    assert!(!pending.borrow_mut().take().unwrap().complete(vec![]));
}

#[test]
#[ignore = "manual large-tree timing fixture"]
fn large_tree_measurements() {
    use std::time::Instant;
    let mut rows = items();
    rows[0].2 = (10..100_009).map(|i| Item(i, "leaf", vec![])).collect();
    rows.truncate(1);
    let selection = signal(None);
    let then = Instant::now();
    let mut ui = TestApp::builder().size(360, 256).mount(|| {
        model(signal(rows))
            .selected(selection)
            .checkboxes()
            .expanded(signal(HashSet::from([1])))
    });
    let build = then.elapsed();
    let then = Instant::now();
    for i in 10..1010 {
        selection.set(Some(i));
        ui.pump_frame();
    }
    let select = then.elapsed();
    let then = Instant::now();
    for _ in 0..100 {
        ui.wheel_at(Point::new(80., 80.), 0., -1.);
    }
    let scroll = then.elapsed();
    ui.wheel_at(Point::new(80., 80.), 0., 200.);
    let then = Instant::now();
    ui.tree_item("Zeus NG").check();
    let check = then.elapsed();
    let then = Instant::now();
    ui.tree_item("Zeus NG").collapse();
    let collapse = then.elapsed();
    eprintln!(
        "100k items, 8 visible, {} retained nodes, build {build:?}, 1000 selections {select:?}, 100 wheel events {scroll:?}, check {check:?}, collapse {collapse:?}",
        ui.smoke_capture().node_count
    );
}
