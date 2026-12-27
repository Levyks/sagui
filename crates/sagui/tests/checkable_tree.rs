#![cfg(feature = "headless")]
use sagui::core::accesskit::{Action, Role};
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
            .accessible_label("Permissions")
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

/// Times a 100,000 item tree, taking the median of several fresh trees:
///
/// cargo test --release -p sagui --features headless --test checkable_tree
/// large_tree -- --ignored --nocapture
#[test]
#[ignore = "manual large-tree timing fixture"]
fn large_tree_measurements() {
    const ROUNDS: usize = 15;
    let rounds: Vec<_> = (0..ROUNDS).map(|_| large_tree_round()).collect();
    let median = |step: usize| {
        let mut times: Vec<_> = rounds.iter().map(|round| round[step]).collect();
        times.sort();
        times[ROUNDS / 2]
    };
    eprintln!(
        "100k items, 8 visible, median of {ROUNDS}, build {:?}, 1000 selections {:?}, \
         100 wheel events {:?}, check {:?}, collapse {:?}",
        median(0),
        median(1),
        median(2),
        median(3),
        median(4)
    );
}

fn large_tree_round() -> [std::time::Duration; 5] {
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
    [build, select, scroll, check, then.elapsed()]
}

#[test]
fn external_collapse_invalidates_pending_and_restarts_on_reopen() {
    let pending = Rc::new(RefCell::new(vec![]));
    let out = pending.clone();
    let expanded = signal(HashSet::from([1, 2]));
    let mut ui = TestApp::builder().mount(|| {
        model(signal(vec![Item(1, "Root", vec![Item(2, "Lazy", vec![])])]))
            .expanded(expanded)
            .lazy(|i| i.0 == 2, move |_, load| out.borrow_mut().push(load))
    });
    let stale = pending.borrow_mut().pop().unwrap();
    expanded.set(HashSet::from([2]));
    ui.pump_frame();
    expanded.set(HashSet::from([1, 2]));
    ui.pump_frame();
    assert!(!stale.complete(vec![Item(3, "Stale", vec![])]));
    let next = pending
        .borrow_mut()
        .pop()
        .expect("reopened ancestor issues a fresh request");
    expanded.set(HashSet::from([1]));
    ui.pump_frame();
    assert!(!next.fail());
    expanded.set(HashSet::from([1, 2]));
    ui.pump_frame();
    assert!(
        pending
            .borrow_mut()
            .pop()
            .unwrap()
            .complete(vec![Item(4, "Loaded", vec![])])
    );
    ui.tree_item("Loaded").expect_visible();
    ui.tree_item("Stale").expect_hidden();
}

#[test]
fn keyboard_skips_disabled_rows_and_returns_to_the_collapsed_parent() {
    let source = signal(vec![
        Item(6, "Locked", vec![]),
        Item(1, "Group", vec![Item(2, "Inside", vec![])]),
        Item(3, "Next", vec![]),
    ]);
    let expanded = signal(HashSet::from([1]));
    let selection = signal(None);
    let mut ui = TestApp::builder().mount(|| model(source).expanded(expanded).selected(selection));
    ui.press_key(Key::Tab, Modifiers::empty());
    ui.press_key(Key::Home, Modifiers::empty());
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(selection.get(), Some(1));
    ui.press_key(Key::Down, Modifiers::empty());
    expanded.set(HashSet::new());
    ui.pump_frame();
    assert!(ui.tree_item("Group").resolve().current);
    ui.press_key(Key::Up, Modifiers::empty());
    assert!(ui.tree_item("Group").resolve().current);
    ui.press_key(Key::Down, Modifiers::empty());
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(selection.get(), Some(3));
    selection.set(Some(404));
    ui.pump_frame();
    assert_eq!(selection.get(), None);
}

#[test]
fn shared_checks_settle_across_two_representations() {
    let roots = signal(items());
    let checks = signal(CheckSet::default());
    let mut ui = TestApp::builder().size(720, 320).mount(|| {
        row![
            model(roots).checked(checks).test_id("summary"),
            model(roots).checked(checks).test_id("detail"),
        ]
    });
    ui.by_test_id("detail").tree_item("Zeus NG").check();
    ui.by_test_id("summary")
        .tree_item("Zeus NG")
        .expect_checked();
    ui.run_until_idle();
}

#[test]
fn toggling_a_leaf_touches_ancestors_and_realized_rows_only() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CLONES: AtomicUsize = AtomicUsize::new(0);
    #[derive(PartialEq, Eq, Hash)]
    struct Counted(u32);
    impl Clone for Counted {
        fn clone(&self) -> Self {
            CLONES.fetch_add(1, Ordering::Relaxed);
            Self(self.0)
        }
    }
    let mut model = items();
    model[0].2.push(Item(
        10,
        "Siblings",
        (11..10_011).map(|i| Item(i, "Hidden", vec![])).collect(),
    ));
    let mut ui = TestApp::builder().mount(|| {
        tree(signal(model), |i| Counted(i.0))
            .children(|i| &i.2)
            .label(|i| i.1)
            .checkboxes()
            .expanded(signal(HashSet::from([Counted(1), Counted(2)])))
    });
    CLONES.store(0, Ordering::Relaxed);
    ui.tree_item("Write parameters").check();
    ui.tree_item("Zeus NG").expect_mixed();
    ui.tree_item("Configuration").expect_mixed();
    assert!(
        CLONES.load(Ordering::Relaxed) < 200,
        "the hidden subtree was traversed on a leaf toggle"
    );
    ui.tree_item("Configuration").check();
    ui.tree_item("Configuration").expect_checked();
    ui.tree_item("Write parameters").uncheck();
    ui.tree_item("Configuration").expect_mixed();
    ui.tree_item("Zeus NG").uncheck();
    ui.tree_item("Configuration").expect_unchecked();
    ui.tree_item("Siblings").expect_unchecked();
}

fn labels(ui: &mut sagui::headless::TestHarness) -> Vec<String> {
    ui.semantics()
        .iter()
        .filter(|node| node.node.role() == sagui::headless::Role::TreeItem)
        .filter_map(|node| node.node.label().map(str::to_owned))
        .collect()
}

#[test]
fn filter_shows_matches_and_ancestors_and_restores_what_was_open() {
    let query = signal(String::new());
    let expanded = signal(HashSet::from([7]));
    let mut ui = TestApp::builder()
        .size(400, 400)
        .mount(|| model(signal(items())).expanded(expanded).filter_text(query));
    query.set("WRITE".into());
    ui.pump_frame();
    assert_eq!(
        labels(&mut ui),
        ["Zeus NG", "Configuration", "Write parameters"]
    );
    assert_eq!(
        expanded.get(),
        HashSet::from([7]),
        "expanded is not written"
    );
    // Closing a branch while filtering is temporary as well.
    ui.tree_item("Configuration").collapse();
    ui.tree_item("Write parameters").expect_hidden();
    assert_eq!(expanded.get(), HashSet::from([7]));
    query.set("read".into());
    ui.pump_frame();
    assert_eq!(
        labels(&mut ui),
        ["Zeus NG", "Configuration", "Read", "Odin F40", "Read"]
    );
    query.set("nothing like it".into());
    ui.pump_frame();
    assert!(labels(&mut ui).is_empty());
    ui.expect_text("No items");
    query.set(String::new());
    ui.pump_frame();
    assert_eq!(labels(&mut ui), ["Zeus NG", "Odin F40", "Read"]);
}

#[test]
fn a_match_with_no_match_below_it_starts_closed_and_opens_to_all_it_holds() {
    let query = signal(String::new());
    let expanded = signal(HashSet::from([1]));
    let mut ui = TestApp::builder()
        .size(400, 400)
        .mount(|| model(signal(items())).expanded(expanded).filter_text(query));
    query.set("configuration".into());
    ui.pump_frame();
    assert_eq!(labels(&mut ui), ["Zeus NG", "Configuration"]);
    ui.tree_item("Configuration").expand();
    assert_eq!(
        labels(&mut ui),
        ["Zeus NG", "Configuration", "Write parameters", "Read"]
    );
    assert_eq!(expanded.get(), HashSet::from([1]));
}

#[test]
fn filter_text_ignores_case_and_accents() {
    let query = signal("configuracao".to_string());
    let mut ui = TestApp::builder().mount(|| {
        tree(
            signal(vec![
                Item(1, "CONFIGURAÇÃO", vec![]),
                Item(2, "Outro", vec![]),
            ]),
            |i| i.0,
        )
        .label(|i| i.1)
        .filter_text(query)
    });
    assert_eq!(labels(&mut ui), ["CONFIGURAÇÃO"]);
    // Decomposed input.
    query.set("c\u{327}a\u{303}o".into());
    ui.pump_frame();
    assert_eq!(labels(&mut ui), ["CONFIGURAÇÃO"]);
}

#[test]
fn a_filter_predicate_tracks_signals_and_leaves_the_tree_alone_when_all_match() {
    let only = signal(None::<u32>);
    let mut ui = TestApp::builder()
        .mount(|| model(signal(items())).filter(move |i| only.get().is_none_or(|id| i.0 == id)));
    assert_eq!(labels(&mut ui), ["Zeus NG", "Odin F40"]);
    only.set(Some(3));
    ui.pump_frame();
    assert_eq!(
        labels(&mut ui),
        ["Zeus NG", "Configuration", "Write parameters"]
    );
    only.set(None);
    ui.pump_frame();
    assert_eq!(labels(&mut ui), ["Zeus NG", "Odin F40"]);
}

#[test]
fn checks_of_hidden_rows_survive_and_parents_count_them() {
    let query = signal(String::new());
    let checks = signal(CheckSet::default());
    let mut ui = TestApp::builder()
        .size(400, 400)
        .mount(|| model(signal(items())).checked(checks).filter_text(query));
    query.set("write".into());
    ui.pump_frame();
    ui.tree_item("Write parameters").check();
    // The only row on screen is checked, but its sibling is not.
    ui.tree_item("Configuration").expect_mixed();
    query.set("diag".into());
    ui.pump_frame();
    assert_eq!(checks.with(|c| c.state(&3)), CheckState::Checked);
    ui.tree_item("Zeus NG").expect_mixed();
    // A parent's box stands for everything below it, hidden rows included.
    ui.tree_item("Zeus NG").check();
    for id in [1, 2, 3, 4, 5] {
        assert_eq!(checks.with(|c| c.state(&id)), CheckState::Checked, "{id}");
    }
}

#[test]
fn check_visible_only_changes_the_rows_on_screen() {
    let query = signal(String::new());
    let checks = signal(CheckSet::default());
    let mut ui = TestApp::builder().size(400, 400).mount(|| {
        model(signal(items()))
            .checked(checks)
            .filter_text(query)
            .check_visible_only()
    });
    query.set("write".into());
    ui.pump_frame();
    // `check()` would expect the parent to end up checked. It stays mixed.
    ui.tree_item("Zeus NG").perform(Action::Click);
    let state = |id| checks.with(|c| c.state(&id));
    assert_eq!(state(3), CheckState::Checked);
    assert_eq!(state(4), CheckState::Unchecked);
    assert_eq!(state(5), CheckState::Unchecked);
    ui.tree_item("Zeus NG").expect_mixed();
    // The visible rows are all checked, so the parent's box clears them.
    ui.tree_item("Zeus NG").perform(Action::Click);
    assert_eq!(state(3), CheckState::Unchecked);
    // A matching group with nothing matching below stands for all of it.
    query.set("odin".into());
    ui.pump_frame();
    ui.tree_item("Odin F40").check();
    assert_eq!(state(8), CheckState::Checked);
}

#[test]
fn missing_checks_are_dropped_unless_asked_to_keep_them() {
    for keep in [false, true] {
        let source = signal(vec![Item(1, "Kept", vec![]), Item(2, "Gone", vec![])]);
        let checks = signal(CheckSet::default());
        let mut ui = TestApp::builder().mount(|| {
            let tree = model(source).checked(checks);
            if keep {
                tree.keep_missing_checks()
            } else {
                tree
            }
        });
        ui.tree_item("Gone").check();
        source.set(vec![Item(1, "Kept", vec![])]);
        ui.pump_frame();
        assert_eq!(checks.with(|c| c.checked().count()), usize::from(keep));
        source.set(vec![Item(1, "Kept", vec![]), Item(2, "Gone", vec![])]);
        ui.pump_frame();
        if keep {
            ui.tree_item("Gone").expect_checked();
        } else {
            ui.tree_item("Gone").expect_unchecked();
        }
    }
}

#[test]
fn custom_check_states_can_be_mixed() {
    let granted = signal(HashSet::from([3u32]));
    let mut ui = TestApp::builder().mount(|| {
        model(signal(items()))
            .expanded(signal(HashSet::from([1])))
            .check_behavior(CheckBehavior::Custom)
            .check_state(move |key| {
                granted.with(|set| match key {
                    1 if set.is_empty() => CheckState::Unchecked,
                    1 => CheckState::Mixed,
                    key if set.contains(key) => CheckState::Checked,
                    _ => CheckState::Unchecked,
                })
            })
            .on_check(move |key, on| {
                granted.update(|set| {
                    if on {
                        set.insert(*key);
                    } else {
                        set.remove(key);
                    }
                })
            })
    });
    ui.tree_item("Zeus NG").expect_mixed();
    ui.tree_item("Diagnostics").check();
    assert!(granted.with(|set| set.contains(&5)));
    granted.set(HashSet::new());
    ui.pump_frame();
    ui.tree_item("Zeus NG").expect_unchecked();
    ui.tree_item("Diagnostics").expect_unchecked();
}

#[test]
fn activation_by_enter_double_click_and_single_click() {
    let activated = signal(Vec::new());
    let selected = signal(None);
    let checks = signal(CheckSet::default());
    let mut ui = TestApp::builder().mount(|| {
        model(signal(items()))
            .selected(selected)
            .checked(checks)
            .on_activate(move |key| activated.update(|v| v.push(*key)))
    });
    ui.tree_item("Odin F40").click();
    assert_eq!((selected.get(), activated.get()), (Some(7), vec![]));
    ui.tree_item("Odin F40").double_click();
    assert_eq!(activated.get(), [7]);
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(activated.get(), [7, 7]);
    ui.press_key(Key::Space, Modifiers::empty());
    ui.tree_item("Odin F40").expect_checked();
    assert_eq!(activated.get(), [7, 7], "Space only checks");

    let activated = signal(0);
    let mut ui = TestApp::builder().mount(|| {
        model(signal(items()))
            .checkboxes()
            .activate_on_click()
            .toggle_on_label_click()
            .on_activate(move |_| activated.update(|n| *n += 1))
    });
    ui.tree_item("Odin F40").click();
    assert_eq!(activated.get(), 1);
    ui.tree_item("Odin F40").expect_checked();
    ui.tree_item("Odin F40").expand();
    assert_eq!(activated.get(), 1, "the chevron does not activate");
}

#[test]
fn source_changes_keep_the_position_or_go_to_the_top() {
    for top in [false, true] {
        let rows = |from: u32| (from..from + 100).map(|i| Item(i, "row", vec![])).collect();
        let source = signal(rows(0));
        let query = signal(String::new());
        let handle = scroll_handle();
        let mut ui = TestApp::builder().size(300, 200).mount(|| {
            let tree = model(source)
                .scroll_handle(handle)
                .filter_text(query)
                .height(200);
            if top {
                tree.on_source_change(ScrollBehavior::Top)
            } else {
                tree
            }
        });
        handle.set(Point::new(0., 600.));
        ui.pump_frame();
        assert_eq!(handle.offset().y, 600.);
        source.set(rows(1000));
        ui.pump_frame();
        assert_eq!(handle.offset().y, if top { 0. } else { 600. });
        handle.set(Point::new(0., 600.));
        ui.pump_frame();
        query.set("ro".into());
        ui.pump_frame();
        assert_eq!(handle.offset().y, 0., "a new search starts at the top");
        handle.scroll_to_key(1050u32);
        ui.pump_frame();
        assert!(handle.offset().y > 1000.);
    }
}

#[test]
fn several_rows_are_selected_with_ctrl_and_shift() {
    let many = signal(HashSet::new());
    let last = signal(None);
    let mut ui = TestApp::builder().size(400, 400).mount(|| {
        model(signal(items()))
            .expanded(signal(HashSet::from([1])))
            .selected(last)
            .selected_many(many)
    });
    let center =
        |ui: &mut sagui::headless::TestHarness, name: &str| ui.tree_item(name).bounds().center();
    let configuration = center(&mut ui, "Configuration");
    let locked = center(&mut ui, "Locked");
    let odin = center(&mut ui, "Odin F40");
    ui.click_at(configuration);
    assert_eq!(many.get(), HashSet::from([2]));
    ui.click_at_with_modifiers(odin, Modifiers::CTRL);
    assert_eq!(many.get(), HashSet::from([2, 7]));
    ui.click_at_with_modifiers(configuration, Modifiers::CTRL);
    assert_eq!(many.get(), HashSet::from([7]));
    ui.click_at(configuration);
    ui.click_at_with_modifiers(odin, Modifiers::SHIFT);
    // The disabled row is not taken.
    assert_eq!(many.get(), HashSet::from([2, 5, 7]));
    ui.click_at(locked);
    assert_eq!(many.get(), HashSet::from([2, 5, 7]));
    ui.click_at(configuration);
    ui.press_key(Key::Down, Modifiers::SHIFT);
    assert_eq!(many.get(), HashSet::from([2, 5]));
    ui.tree_item("Diagnostics").expect_selected();
    assert_eq!(last.get(), Some(5));
}

struct Node(u32, String, bool);
fn node(id: u32, name: &str, branch: bool) -> Node {
    Node(id, name.into(), branch)
}

#[test]
fn loaded_children_show_loading_failure_retry_and_empty_rows() {
    let replies = Rc::new(RefCell::new(Vec::<Reply<Node>>::new()));
    let out = replies.clone();
    let expanded = signal(HashSet::new());
    let mut ui = TestApp::builder().size(400, 300).mount(|| {
        tree(
            signal(vec![node(1, "First", true), node(2, "Second", true)]),
            |n| n.0,
        )
        .label(|n| &n.1)
        .expanded(expanded)
        .accessible_label("Folders")
        .load_children(|n| n.2, move |_, reply| out.borrow_mut().push(reply))
    });
    ui.tree_item("First").expand();
    ui.expect_text("Loading\u{2026}");
    let take = || replies.borrow_mut().pop().expect("a request");
    take().fail("Server is down");
    ui.run_until_idle();
    ui.by_text("Retry").expect_visible();
    ui.button("Retry").click();
    ui.expect_text("Loading\u{2026}");
    // A dropped reply is a failure too.
    drop(take());
    ui.run_until_idle();
    ui.button("Retry").click();
    // Answered from a worker thread.
    let reply = take();
    std::thread::spawn(move || reply.page(vec![node(3, "Child", false)], false))
        .join()
        .unwrap();
    ui.run_until_idle();
    ui.tree_item("Child").expect_visible();
    ui.tree_item("Second").expand();
    take().page(Vec::new(), false);
    ui.run_until_idle();
    ui.expect_text("No items");
    ui.assert_accessible();
}

#[test]
fn a_branch_awaits_its_children() {
    let expanded = signal(HashSet::new());
    let asked = Rc::new(std::cell::Cell::new(0));
    let (count, alive) = (asked.clone(), std::sync::Arc::new(()));
    let held = alive.clone();
    let mut ui = TestApp::builder().size(400, 300).mount(move || {
        tree(
            signal(vec![node(1, "Ready", true), node(2, "Never", true)]),
            |n| n.0,
        )
        .label(|n| &n.1)
        .expanded(expanded)
        .await_children(
            |n| n.2,
            move |&id| {
                count.set(count.get() + 1);
                let (first, held) = (count.get() == 1, held.clone());
                async move {
                    if id == 2 {
                        std::future::pending::<()>().await;
                        drop(held);
                    }
                    if first {
                        return Err("Server is down");
                    }
                    Ok(vec![node(3, "Child", false)])
                }
            },
        )
    });
    ui.tree_item("Ready").expand();
    ui.run_until_idle();
    ui.button("Retry").click();
    ui.run_until_idle();
    ui.tree_item("Child").expect_visible();
    ui.tree_item("Never").expand();
    ui.expect_text("Loading\u{2026}");
    assert_eq!(asked.get(), 3);
    assert!(std::sync::Arc::strong_count(&alive) > 1);
    drop(ui);
    assert_eq!(std::sync::Arc::strong_count(&alive), 1, "the future stops");
}

#[test]
fn the_keyboard_retries_a_failed_branch() {
    let loads = Rc::new(std::cell::Cell::new(0));
    let count = loads.clone();
    let mut ui = TestApp::builder().mount(|| {
        tree(signal(vec![node(1, "First", true)]), |n| n.0)
            .label(|n| &n.1)
            .lazy(
                |n| n.2,
                move |_, request| {
                    count.set(count.get() + 1);
                    request.fail();
                },
            )
    });
    ui.press_key(Key::Tab, Modifiers::empty());
    ui.press_key(Key::Right, Modifiers::empty());
    assert_eq!(loads.get(), 1);
    ui.press_key(Key::Right, Modifiers::empty());
    assert_eq!(loads.get(), 2);
}

#[test]
fn remote_top_rows_load_page_retry_and_search() {
    type Asked = Rc<RefCell<Vec<(Query, Reply<Node>)>>>;
    let asked = Asked::default();
    let out = asked.clone();
    let query = signal(String::new());
    let mut ui = TestApp::builder().size(300, 200).mount(|| {
        let source = remote(move |query, reply| out.borrow_mut().push((query, reply)))
            .page_size(20)
            .debounce(std::time::Duration::ZERO);
        tree(source, |n: &Node| n.0)
            .label(|n| &n.1)
            .filter_text(query)
            .height(200)
    });
    ui.run_until_idle();
    ui.expect_text("Loading\u{2026}");
    let take = || asked.borrow_mut().pop().expect("a request");
    take().1.fail("No network");
    ui.run_until_idle();
    ui.by_text("No network").expect_visible();
    ui.button("Retry").click();
    ui.run_until_idle();
    let page = |from: u32| (from..from + 20).map(|i| node(i, &format!("Row {i}"), false));
    take().1.page(page(0).collect(), true);
    ui.run_until_idle();
    ui.tree_item("Row 0").expect_visible();
    assert!(asked.borrow().is_empty(), "no page before the end is near");
    ui.wheel_at(Point::new(100., 100.), 0., -100.);
    ui.run_until_idle();
    let (next, reply) = take();
    assert_eq!(next.offset, 20);
    reply.page(page(20).collect(), false);
    ui.run_until_idle();
    ui.tree_item("Row 39").scroll_into_view();
    query.set("zz".into());
    ui.run_until_idle();
    let (next, reply) = take();
    assert_eq!(next.text, "zz");
    reply.page(Vec::new(), false);
    ui.run_until_idle();
    ui.expect_text("No items");
}

#[test]
fn trailing_views_get_counts_and_follow_the_checks() {
    let checks = signal(CheckSet::default());
    let mut ui = TestApp::builder().size(400, 400).mount(|| {
        model(signal(items()))
            .checked(checks)
            .expanded(signal(HashSet::from([1])))
            .trailing(|row| {
                text(if row.branch {
                    format!("{}: {} of {}", row.label, row.checked_count, row.leaf_count)
                } else {
                    String::new()
                })
            })
    });
    // Disabled rows are not counted.
    ui.expect_text("Zeus NG: 0 of 3");
    ui.expect_text("Configuration: 0 of 2");
    ui.tree_item("Diagnostics").check();
    ui.expect_text("Zeus NG: 1 of 3");
    ui.tree_item("Configuration").check();
    ui.expect_text("Zeus NG: 3 of 3");
    ui.expect_text("Configuration: 2 of 2");
    ui.expect_no_overflow();
}

#[test]
fn independent_checks_keep_counts_too() {
    let mut ui = TestApp::builder().size(400, 400).mount(|| {
        model(signal(items()))
            .checkboxes()
            .check_behavior(CheckBehavior::Independent)
            .expanded(signal(HashSet::from([1])))
            .trailing(|row| text(format!("{}={}", row.key, row.checked_count)))
    });
    ui.tree_item("Diagnostics").check();
    ui.expect_text("1=1");
    ui.tree_item("Diagnostics").uncheck();
    ui.expect_text("1=0");
}

#[test]
fn a_matching_lazy_branch_can_be_opened_while_filtering() {
    let query = signal(String::new());
    let pending = Rc::new(RefCell::new(None));
    let out = pending.clone();
    let expanded = signal(HashSet::new());
    let mut ui = TestApp::builder().mount(|| {
        tree(signal(vec![node(1, "Later", true)]), |n| n.0)
            .label(|n| &n.1)
            .expanded(expanded)
            .filter_text(query)
            .lazy(|n| n.2, move |_, load| *out.borrow_mut() = Some(load))
    });
    query.set("lat".into());
    ui.pump_frame();
    assert!(
        pending.borrow().is_none(),
        "a filter does not load by itself"
    );
    ui.tree_item("Later").expand();
    let load = pending.borrow_mut().take().expect("a request");
    assert!(load.complete(vec![node(2, "Later too", false), node(3, "Other", false)]));
    ui.pump_frame();
    assert_eq!(labels(&mut ui), ["Later", "Later too"]);
    query.set(String::new());
    ui.pump_frame();
    assert_eq!(labels(&mut ui), ["Later"]);
    assert_eq!(expanded.get(), HashSet::new());
}

#[test]
fn selected_rows_can_be_a_vec_in_the_order_of_choice() {
    let many = signal(Vec::new());
    let mut ui = TestApp::builder().size(400, 400).mount(|| {
        model(signal(items()))
            .expanded(signal(HashSet::from([1])))
            .selected_many(many)
    });
    let odin = ui.tree_item("Odin F40").bounds().center();
    let configuration = ui.tree_item("Configuration").bounds().center();
    ui.click_at(odin);
    ui.click_at_with_modifiers(configuration, Modifiers::CTRL);
    assert_eq!(many.get(), [7, 2]);
}

/// Positions across and down.
type Marks = Vec<(f64, f64)>;

/// Where each connector stops, as `(right end, height)`, and the left edge of
/// each check box.
fn connectors(ui: &sagui::headless::TestHarness) -> (Marks, Marks) {
    use sagui_core::render::RenderCommand;
    let theme = Theme::sagui();
    let (mut ends, mut boxes) = (Vec::new(), Vec::new());
    for command in ui.commands() {
        match command {
            RenderCommand::FillRect { rect, brush }
                if *brush == theme.colors.tree_line.into() && rect.width() > rect.height() =>
            {
                ends.push((rect.x1, rect.center().y));
            }
            RenderCommand::StrokeRoundedRect { rect, .. }
                if rect.rect().width() == f64::from(theme.check.size) =>
            {
                boxes.push((rect.rect().x0, rect.rect().center().y));
            }
            _ => {}
        }
    }
    (ends, boxes)
}

#[test]
fn connectors_reach_the_check_box_of_a_leaf_and_stop_before_a_chevron() {
    let ui = TestApp::builder().size(400, 300).mount(|| {
        model(signal(items()))
            .checkboxes()
            .expanded(signal(HashSet::from([1])))
    });
    let (ends, boxes) = connectors(&ui);
    let at = |list: &[(f64, f64)], y: f64| {
        list.iter()
            .find(|item| (item.1 - y).abs() <= 1.)
            .map(|item| item.0)
    };
    // Rows: Zeus, Configuration (a branch), Diagnostics, Locked, Odin.
    let row = |name: f64| 4. + 32. * name + 16.;
    for leaf in [row(2.), row(3.)] {
        let (end, check) = (at(&ends, leaf).unwrap(), at(&boxes, leaf).unwrap());
        assert!((check - end - 4.).abs() <= 1., "{end} against {check}");
    }
    // The chevron's left edge is a quarter of the icon left of its centre.
    let (branch, leaf) = (at(&ends, row(1.)).unwrap(), at(&ends, row(2.)).unwrap());
    let chevron = 4. + 4. + 24. + 12. - 4.;
    assert!((2. ..=4.).contains(&(chevron - branch)), "{branch}");
    assert!(leaf > branch);
}

/// A path is rasterized on the CPU by GDI and Direct2D, over all it spans, so
/// only the rounded corners are paths and the rest are rectangles.
#[test]
fn connectors_are_crisp_rectangles_with_small_corners() {
    use sagui_core::render::{PathOp, RenderCommand};
    let tree_line = Theme::sagui().colors.tree_line.into();
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let ui = TestApp::builder()
            .size(400, 300)
            .scale(scale)
            .mount(|| model(signal(items())).expanded(signal(HashSet::from([1, 2]))));
        let (mut rects, mut corners) = (0, 0);
        for command in ui.commands() {
            match command {
                RenderCommand::FillRect { rect, brush } if *brush == tree_line => {
                    for edge in [rect.x0, rect.y0, rect.x1, rect.y1] {
                        let device = edge * scale;
                        assert!(
                            (device - device.round()).abs() < 1e-6,
                            "{rect:?} at {scale}"
                        );
                    }
                    rects += 1;
                }
                RenderCommand::StrokePath { path, brush, .. } if *brush == tree_line => {
                    let [PathOp::MoveTo(from), PathOp::QuadTo(_, to)] = path.ops[..] else {
                        panic!("not a corner: {:?}", path.ops);
                    };
                    assert!((to.x - from.x).abs() < 12. && (to.y - from.y).abs() < 12.);
                    corners += 1;
                }
                _ => {}
            }
        }
        assert!(rects > 0 && corners > 0, "{rects} {corners} at {scale}");
    }
}

#[test]
fn expanded_branches_stay_open_when_the_source_is_replaced() {
    let source = signal(items());
    let mut ui = TestApp::builder().size(400, 400).mount(|| model(source));
    ui.tree_item("Zeus NG").expand();
    ui.tree_item("Configuration").expand();
    // New values under the same keys, as a reload gives.
    source.set(vec![Item(
        1,
        "Zeus NG 2",
        vec![Item(2, "Setup", vec![Item(3, "Write parameters", vec![])])],
    )]);
    ui.pump_frame();
    ui.tree_item("Setup").expect_visible();
    ui.tree_item("Write parameters").expect_visible();
}

fn ms(ms: u64) -> std::time::Duration {
    std::time::Duration::from_millis(ms)
}

/// The tree of `items` with motion on and Zeus open.
fn moving(expanded: RwSignal<HashSet<u32>>, height: f64) -> sagui::headless::TestApp {
    TestApp::builder()
        .size(400, height)
        .reduced_motion(false)
        .mount(move || model(signal(items())).expanded(expanded))
}

/// A movement cut short is over a tick later.
fn at_rest(ui: &mut sagui::headless::TestApp) -> bool {
    ui.advance_time(ms(1));
    !ui.is_animating()
}

/// Where the label of each row is drawn, moved or not.
fn drawn(ui: &sagui::headless::TestApp, label: &str) -> Vec<f64> {
    use sagui_core::render::RenderCommand;
    ui.commands()
        .iter()
        .filter_map(|c| match c {
            RenderCommand::DrawText { text, origin, .. } if text == label => Some(origin.y),
            _ => None,
        })
        .collect()
}

#[test]
fn an_opened_branch_slides_out_from_under_its_row() {
    let expanded = signal(HashSet::from([1]));
    let mut ui = moving(expanded, 400.);
    let before = drawn(&ui, "Diagnostics")[0];
    ui.tree_item("Configuration").expand();
    // Laid out and reachable where it ends up.
    let laid = ui.tree_item("Diagnostics").bounds().y0;
    assert_eq!(laid, 4. + 4. * 32.);
    assert!(drawn(&ui, "Diagnostics")[0] < before + 1.);
    ui.advance_time(ms(60));
    let mid = drawn(&ui, "Diagnostics")[0];
    assert!(mid > before && mid < before + 64., "{mid} from {before}");
    assert!(ui.is_animating());
    ui.advance_time(ms(300));
    assert_eq!(drawn(&ui, "Diagnostics")[0], before + 64.);
    assert!(!ui.is_animating());
}

#[test]
fn a_closed_branch_slides_back_and_its_rows_stay_until_it_has() {
    let expanded = signal(HashSet::from([1, 2]));
    let mut ui = moving(expanded, 400.);
    let row = drawn(&ui, "Write parameters")[0];
    let after = drawn(&ui, "Diagnostics")[0];
    ui.tree_item("Configuration").collapse();
    ui.tree_item("Write parameters").expect_hidden();
    ui.advance_time(ms(60));
    let leaving = drawn(&ui, "Write parameters")[0];
    let mid = drawn(&ui, "Diagnostics")[0];
    assert!(leaving < row, "{leaving} from {row}");
    assert!(mid < after && mid > after - 64.);
    ui.advance_time(ms(300));
    assert!(drawn(&ui, "Write parameters").is_empty());
    assert_eq!(drawn(&ui, "Diagnostics")[0], after - 64.);
    assert!(!ui.is_animating());
}

#[test]
fn rows_in_view_before_a_tall_branch_opened_are_still_drawn() {
    let expanded = signal(HashSet::from([1]));
    // Room for five rows.
    let mut ui = moving(expanded, 168.);
    let before = drawn(&ui, "Odin F40")[0];
    ui.tree_item("Configuration").expand();
    assert_eq!(drawn(&ui, "Odin F40"), [before]);
}

#[test]
fn keys_held_down_the_application_and_the_filter_do_not_slide() {
    let expanded = signal(HashSet::from([1]));
    let query = signal(String::new());
    let mut ui = TestApp::builder()
        .size(400, 400)
        .reduced_motion(false)
        .mount(move || model(signal(items())).expanded(expanded).filter_text(query));
    // Set by the application.
    expanded.set(HashSet::from([1, 2]));
    ui.pump_frame();
    assert!(at_rest(&mut ui));
    // By key, then again while it still moves.
    ui.tree_item("Configuration").select();
    ui.press_key(Key::Left, Modifiers::empty());
    assert!(ui.is_animating());
    ui.press_key(Key::Right, Modifiers::empty());
    assert!(at_rest(&mut ui));
    // A new search cuts a movement short.
    ui.press_key(Key::Left, Modifiers::empty());
    query.set("read".into());
    ui.pump_frame();
    assert!(at_rest(&mut ui));
    ui.tree_item("Configuration").collapse();
    assert!(at_rest(&mut ui));
}

#[test]
fn a_lazy_branch_slides_in_its_loading_row() {
    let pending = Rc::new(RefCell::new(vec![]));
    let out = pending.clone();
    let mut ui = TestApp::builder()
        .size(400, 300)
        .reduced_motion(false)
        .mount(move || {
            model(signal(vec![
                Item(1, "Lazy", vec![]),
                Item(2, "Next", vec![]),
            ]))
            .lazy(|i| i.0 == 1, move |_, load| out.borrow_mut().push(load))
        });
    let before = drawn(&ui, "Next")[0];
    ui.tree_item("Lazy").expand();
    ui.advance_time(ms(60));
    let mid = drawn(&ui, "Next")[0];
    assert!(mid > before && mid < before + 32., "{mid} from {before}");
    let load = pending.borrow_mut().pop().unwrap();
    assert!(load.complete(vec![Item(3, "Child", vec![])]));
    ui.pump_frame();
    assert_eq!(drawn(&ui, "Next")[0], before + 32.);
    assert!(at_rest(&mut ui));
}

#[test]
fn a_view_in_a_row_slides_with_its_row() {
    let expanded = signal(HashSet::from([1]));
    let mut ui = TestApp::builder()
        .size(400, 400)
        .reduced_motion(false)
        .mount(move || {
            model(signal(items()))
                .expanded(expanded)
                .trailing(|row| text(format!("about {}", row.label)))
        });
    let gap = |ui: &sagui::headless::TestApp| {
        drawn(ui, "about Diagnostics")[0] - drawn(ui, "Diagnostics")[0]
    };
    let before = gap(&ui);
    ui.tree_item("Configuration").expand();
    ui.advance_time(ms(60));
    assert!(
        (gap(&ui) - before).abs() < 0.01,
        "{} and {before}",
        gap(&ui)
    );
    ui.advance_time(ms(300));
    assert!((gap(&ui) - before).abs() < 0.01);
}

/// What a tree with a button on every row saw, mounted with motion on and
/// Zeus and Configuration open.
struct Views {
    ui: TestApp,
    expanded: RwSignal<HashSet<u32>>,
    items: RwSignal<Vec<Item>>,
    pressed: Rc<RefCell<Vec<String>>>,
    built: Rc<RefCell<Vec<String>>>,
    selected: RwSignal<Option<u32>>,
    shown: RwSignal<bool>,
}

/// The button is the whole row (`row`) or its `trailing` view. Pressing it
/// closes the branch `close` names, if any.
fn button_rows(custom: bool, close: Option<u32>) -> Views {
    let expanded = signal(HashSet::from([1, 2]));
    let selected = signal(None);
    let shown = signal(true);
    let rows = signal(items());
    let pressed = Rc::new(RefCell::new(Vec::new()));
    let built = Rc::new(RefCell::new(Vec::new()));
    let (seen, made) = (pressed.clone(), built.clone());
    let ui = TestApp::builder()
        .size(400, 400)
        .reduced_motion(false)
        .mount(move || {
            when(shown, move || {
                let (seen, made) = (seen.clone(), made.clone());
                let view = move |row: TreeRow<u32>| {
                    made.borrow_mut().push(row.label.clone());
                    let (seen, name) = (seen.clone(), row.label.clone());
                    button(format!("view {}", row.label)).on_click(move || {
                        seen.borrow_mut().push(name.clone());
                        if let Some(branch) = close {
                            expanded.update(|open| {
                                open.remove(&branch);
                            });
                        }
                    })
                };
                let tree = model(rows).expanded(expanded).selected(selected);
                if custom {
                    tree.row(view)
                } else {
                    tree.trailing(view)
                }
            })
        });
    Views {
        ui,
        expanded,
        items: rows,
        pressed,
        built,
        selected,
        shown,
    }
}

/// The names screen readers are told.
fn named(ui: &TestApp) -> Vec<String> {
    ui.accessibility_tree()
        .nodes
        .iter()
        .filter_map(|(_, n)| n.label().map(str::to_owned))
        .collect()
}

#[test]
fn views_of_leaving_rows_are_drawn_and_nothing_else() {
    for custom in [true, false] {
        let mut v = button_rows(custom, None);
        let view = "view Write parameters";
        let at = drawn(&v.ui, view)[0];
        let point = v.ui.button(view).bounds().center();
        v.ui.tree_item("Configuration").collapse();
        v.ui.advance_time(ms(60));
        let mid = drawn(&v.ui, view);
        assert_eq!(mid.len(), 1, "custom {custom}: gone mid-slide");
        assert!(mid[0] < at, "custom {custom}: {mid:?} from {at}");
        if custom {
            assert!(drawn(&v.ui, "Write parameters").is_empty(), "plain label");
        }
        assert!(
            !named(&v.ui).iter().any(|n| n == view),
            "custom {custom}: read"
        );
        let moved = point + sagui_core::geometry::Vec2::new(0., mid[0] - at);
        v.ui.click_at(moved);
        for _ in 0..16 {
            v.ui.press_key(Key::Tab, Modifiers::empty());
            v.ui.press_key(Key::Enter, Modifiers::empty());
        }
        let pressed = v.pressed.borrow();
        assert!(
            !pressed.iter().any(|n| n == "Write parameters"),
            "custom {custom}: {pressed:?}"
        );
        drop(pressed);
        v.ui.advance_time(ms(300));
        assert!(
            drawn(&v.ui, view).is_empty(),
            "custom {custom}: still there"
        );
        assert!(!v.ui.is_animating());
    }
}

#[test]
fn focus_in_a_leaving_view_moves_to_the_branch_row() {
    for custom in [true, false] {
        // Its own press closes the branch it is in, or a screen reader does.
        for close in [Some(2), None] {
            let mut v = button_rows(custom, close);
            v.ui.button("view Write parameters").click();
            if close.is_none() {
                v.ui.button("view Write parameters").expect_focused();
                v.ui.tree_item("Configuration").collapse();
            }
            v.ui.by_role(Role::Tree).expect_focused();
            v.ui.press_key(Key::Enter, Modifiers::empty());
            assert_eq!(v.selected.get(), Some(2), "custom {custom} {close:?}");
        }
    }
}

#[test]
fn reopening_while_closing_keeps_the_views() {
    for custom in [true, false] {
        let mut v = button_rows(custom, None);
        let builds = |v: &Views| {
            let built = v.built.borrow();
            built.iter().filter(|n| *n == "Write parameters").count()
        };
        let once = builds(&v);
        v.ui.tree_item("Configuration").collapse();
        v.ui.advance_time(ms(60));
        v.ui.tree_item("Configuration").expand();
        v.ui.advance_time(ms(30));
        assert_eq!(builds(&v), once, "custom {custom}");
        v.ui.button("view Write parameters").click();
        assert_eq!(v.pressed.borrow().len(), 1);
    }
}

#[test]
fn a_slide_survives_its_row_or_its_tree_going_away() {
    for custom in [true, false] {
        let mut v = button_rows(custom, None);
        v.ui.tree_item("Configuration").collapse();
        v.ui.advance_time(ms(60));
        v.items.update(|items| {
            items[0].2[0].2.remove(0);
        });
        v.ui.advance_time(ms(1));
        assert!(drawn(&v.ui, "view Write parameters").is_empty());
        v.ui.advance_time(ms(300));
        assert!(!v.ui.is_animating());

        let mut v = button_rows(custom, None);
        v.ui.tree_item("Configuration").collapse();
        v.ui.advance_time(ms(60));
        v.shown.set(false);
        v.ui.advance_time(ms(1));
        v.expanded.set(HashSet::new());
        v.ui.advance_time(ms(300));
        assert!(drawn(&v.ui, "view Write parameters").is_empty());
        assert!(!v.ui.is_animating());
    }
}
