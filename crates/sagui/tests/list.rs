#![cfg(feature = "headless")]
use sagui::{
    core::{
        accesskit::{Action, Role},
        event::{Key, Modifiers},
        geometry::Point,
        touch::TouchPhase,
    },
    headless::TestApp,
    prelude::*,
    widgets::{Query, Reply, remote},
};
use std::{cell::Cell, cell::RefCell, collections::VecDeque, rc::Rc};

const NONE: Modifiers = Modifiers::empty();

struct Person {
    id: u32,
    name: String,
    team: &'static str,
}

fn people(count: u32) -> RwSignal<Vec<Person>> {
    signal(
        (0..count)
            .map(|id| Person {
                id,
                name: format!("Person {id}"),
                team: if id < count / 2 { "Red" } else { "Blue" },
            })
            .collect(),
    )
}

fn options(ui: &mut TestApp) -> Vec<String> {
    ui.semantics()
        .into_iter()
        .filter(|node| node.node.role() == Role::ListBoxOption)
        .map(|node| node.name().to_owned())
        .collect()
}

fn counter() -> (Rc<Cell<usize>>, Rc<Cell<usize>>) {
    let count = Rc::new(Cell::new(0));
    (count.clone(), count)
}

#[test]
fn a_hundred_thousand_custom_rows_build_only_what_is_in_sight() {
    let rows = people(100_000);
    let selected = signal(None::<u32>);
    let (built, builds) = counter();
    let (read, reads) = counter();
    let mut ui = TestApp::builder().size(300, 320).mount(|| {
        list(rows, |p| p.id)
            .label(|p| &p.name)
            .item(move |person| {
                builds.set(builds.get() + 1);
                let reads = reads.clone();
                label(move || {
                    reads.set(reads.get() + 1);
                    person.with(|p| p.name.clone())
                })
            })
            .selected(selected)
    });
    let first = built.get();
    assert!((9..=14).contains(&first), "{first}");

    // Idle does nothing.
    let before = read.get();
    ui.pump_frame();
    ui.pump_frame();
    assert_eq!((built.get(), read.get()), (first, before));

    // Editing one item updates it in place.
    rows.update(|p| p[1].name = "Renamed".into());
    ui.pump_frame();
    ui.expect_text("Renamed");
    assert_eq!(built.get(), first);
    assert!(read.get() - before <= 2 * first);

    // Selecting builds nothing.
    selected.set(Some(3));
    ui.pump_frame();
    assert_eq!(built.get(), first);

    ui.wheel_at(Point::new(50., 100.), 0., -20.);
    assert!(built.get() > first && built.get() <= 3 * first);
    ui.by_role(Role::ListBoxOption)
        .name("Person 0")
        .expect_hidden();

    ui.press_key(Key::Tab, NONE);
    ui.press_key(Key::End, NONE);
    assert_eq!(selected.get(), Some(99_999));
    ui.by_role(Role::ListBoxOption)
        .name("Person 99999")
        .expect_selected();
    ui.press_key(Key::Up, NONE);
    assert_eq!(selected.get(), Some(99_998));
    ui.press_key(Key::Home, NONE);
    ui.press_key(Key::PageDown, NONE);
    let paged = selected.get().unwrap();
    assert!((5..=12).contains(&paged), "{paged}");
    assert!(built.get() < 100, "{}", built.get());
    assert!(ui.smoke_capture().node_count < 30);
}

#[test]
fn a_view_follows_its_item_and_a_removed_item_does_not_panic() {
    let rows = people(3);
    let picked = signal(None::<u32>);
    let (built, builds) = counter();
    let mut ui = TestApp::builder().mount(|| {
        list(rows, |p| p.id)
            .label(|p| &p.name)
            .item(move |person| {
                builds.set(builds.get() + 1);
                // Reads the selection too, so it can re-run while its item goes.
                label(move || {
                    let mark = if picked.get().is_some() { "*" } else { "" };
                    person.with(|p| format!("{}{mark}", p.name))
                })
            })
            .selected(picked)
            .accessible_label("People")
    });
    rows.update(|p| p.reverse());
    ui.pump_frame();
    assert_eq!(options(&mut ui), ["Person 2", "Person 1", "Person 0"]);
    assert_eq!(built.get(), 3);
    picked.set(Some(1));
    ui.pump_frame();
    rows.update(|p| p.retain(|p| p.id != 1));
    picked.set(None);
    ui.pump_frame();
    assert_eq!(picked.get(), None);
    assert_eq!(built.get(), 3);
    ui.expect_text("Person 0");
    ui.assert_accessible();
}

#[test]
fn groups_have_sticky_headers_and_named_semantics() {
    let rows = people(40);
    let selected = signal(None::<u32>);
    let mut ui = TestApp::builder().size(300, 200).mount(|| {
        list(rows, |p| p.id)
            .label(|p| &p.name)
            .group_by(|p| p.team)
            .separators()
            .selected(selected)
    });
    let red = ui.by_role(Role::Group).name("Red").resolve().id;
    let first = ui.by_role(Role::ListBoxOption).name("Person 0").resolve();
    assert_eq!(first.parent, red);
    let size = first.node.size_of_set();
    assert_eq!((first.node.position_in_set(), size), (Some(1), Some(40)));
    // The system counts from zero, and asks what holds the rows how many there are.
    let told = ui.accessibility_tree().nodes;
    let node = |id| &told.iter().find(|(own, _)| *own == id).unwrap().1;
    assert_eq!(node(first.id).position_in_set(), Some(0));
    assert_eq!(node(red).size_of_set(), Some(40));

    let top = |ui: &mut TestApp| {
        ui.text_runs()
            .into_iter()
            .find(|run| run.text == "Red")
            .map(|run| run.bounds.y0)
    };
    let stuck = top(&mut ui).unwrap();
    ui.wheel_at(Point::new(50., 100.), 0., -4.);
    assert_eq!(top(&mut ui), Some(stuck), "the header stays on top");
    ui.by_role(Role::Group).name("Red").expect_visible();

    // Keyboard crosses the group and the header never covers the row.
    ui.press_key(Key::Tab, NONE);
    ui.press_key(Key::Home, NONE);
    for _ in 0..20 {
        ui.press_key(Key::Down, NONE);
    }
    assert_eq!(selected.get(), Some(20));
    ui.by_role(Role::ListBoxOption)
        .name("Person 20")
        .expect_selected();
    ui.press_key(Key::Up, NONE);
    for _ in 0..19 {
        ui.press_key(Key::Up, NONE);
    }
    assert_eq!(selected.get(), Some(0));
    let header = ui
        .text_runs()
        .into_iter()
        .find(|r| r.text == "Red")
        .unwrap();
    let option = ui.by_role(Role::ListBoxOption).name("Person 0").bounds();
    assert!(option.y0 >= header.bounds.y1, "{option:?} {header:?}");
}

#[test]
fn several_can_be_chosen_in_order_and_disabled_rows_are_skipped() {
    let rows = people(8);
    let many = signal(Vec::<u32>::new());
    let last = signal(None::<u32>);
    let mut ui = TestApp::builder().size(300, 400).mount(|| {
        list(rows, |p| p.id)
            .label(|p| &p.name)
            .disabled_if(|p| p.id == 2)
            .selected_many(many)
            .selected(last)
    });
    ui.by_role(Role::ListBoxOption).name("Person 3").click();
    let at = ui
        .by_role(Role::ListBoxOption)
        .name("Person 1")
        .bounds()
        .center();
    ui.click_at_with_modifiers(at, Modifiers::CTRL);
    assert_eq!(many.get(), [3, 1]);
    ui.by_role(Role::ListBoxOption)
        .name("Person 2")
        .expect_disabled();
    // Down from 1 skips the disabled row and replaces the selection.
    ui.press_key(Key::Down, NONE);
    assert_eq!(many.get(), [3]);
    ui.press_key(Key::Down, Modifiers::SHIFT);
    assert_eq!(many.get(), [3, 4]);
    // Ctrl moves without choosing, Space toggles.
    ui.press_key(Key::Down, Modifiers::CTRL);
    assert_eq!(many.get(), [3, 4]);
    ui.press_key(Key::Space, NONE);
    assert_eq!(many.get(), [3, 4, 5]);
    ui.press_key(Key::Char('a'), Modifiers::CTRL);
    assert_eq!(many.get().len(), 7);
    ui.by_role(Role::ListBoxOption).name("Person 6").click();
    assert_eq!(many.get(), [6]);
    assert_eq!(
        last.get(),
        Some(6),
        "`selected` follows the last chosen row"
    );
    assert!(
        ui.by_role(Role::ListBox)
            .resolve()
            .node
            .is_multiselectable()
    );
}

#[test]
fn activate_menu_and_type_ahead() {
    let rows = signal(vec!["Alpha", "Bravo", "Charlie", "Delta"]);
    let selected = signal(None::<&'static str>);
    let activated = signal(Vec::<&'static str>::new());
    let removed = signal(None::<&'static str>);
    let mut ui = TestApp::builder().size(400, 300).mount(|| {
        list(rows, |name| *name)
            .format_label(|name| (*name).to_owned())
            .selected(selected)
            .on_activate(move |name| activated.update(|a| a.push(name)))
            .row_menu(move |name| {
                let name = *name;
                vec![MenuItem::action(format!("Remove {name}"), move |_| {
                    removed.set(Some(name))
                })]
            })
    });
    ui.by_role(Role::ListBoxOption).name("Bravo").click();
    assert!(activated.get().is_empty());
    ui.press_key(Key::Enter, NONE);
    let charlie = ui.by_role(Role::ListBoxOption).name("Charlie").bounds();
    ui.double_click_at(charlie.center());
    assert_eq!(activated.get(), ["Bravo", "Charlie"]);

    ui.type_text("d");
    assert_eq!(selected.get(), Some("Delta"));
    ui.advance_time(std::time::Duration::from_secs(2));
    ui.type_text("a");
    assert_eq!(selected.get(), Some("Alpha"));

    ui.right_click_at(charlie.center());
    assert_eq!(selected.get(), Some("Charlie"));
    ui.menu_item("Remove Charlie").click();
    assert_eq!(removed.get(), Some("Charlie"));
    ui.press_key(Key::F(10), Modifiers::SHIFT);
    ui.menu_item("Remove Charlie").expect_visible();
}

#[test]
fn rows_can_have_their_own_heights_and_touch_scrolls() {
    let rows = signal((0..1000u32).collect::<Vec<_>>());
    let scroll = scroll_handle();
    let mut ui = TestApp::builder().size(300, 200).mount(|| {
        list(rows, |n| *n)
            .format_label(|n| format!("Row {n}"))
            .row_height(|n| if n % 2 == 0 { 30. } else { 50. })
            .scroll_handle(scroll)
    });
    let a = ui.by_role(Role::ListBoxOption).name("Row 0").bounds();
    let b = ui.by_role(Role::ListBoxOption).name("Row 1").bounds();
    assert_eq!((a.height(), b.height()), (30., 50.));
    ui.touch(TouchPhase::Started, 1, Point::new(60., 160.));
    ui.touch(TouchPhase::Moved, 1, Point::new(60., 100.));
    ui.touch(TouchPhase::Moved, 1, Point::new(60., 60.));
    ui.touch(TouchPhase::Cancelled, 1, Point::new(60., 60.));
    ui.pump_frame();
    assert!(scroll.offset().y > 50., "{:?}", scroll.offset());
    assert_eq!(scroll.max_offset().y, 500. * 80. + 8. - 200.);
}

#[test]
fn a_scroll_handle_reveals_keys_and_restores_the_position() {
    let rows = people(10_000);
    let scroll = scroll_handle();
    let shown = signal(true);
    let mut ui = TestApp::builder().size(300, 320).mount(|| {
        col![dyn_view(
            move || shown.get(),
            move |&shown| if shown {
                list(rows, |p| p.id)
                    .label(|p| &p.name)
                    .scroll_handle(scroll)
                    .height(300)
                    .boxed()
            } else {
                ().boxed()
            }
        )]
    });
    scroll.scroll_to_key(5000u32);
    ui.pump_frame();
    ui.by_role(Role::ListBoxOption)
        .name("Person 5000")
        .expect_visible();
    let at = scroll.offset();
    assert!(at.y > 0.);
    shown.set(false);
    ui.pump_frame();
    shown.set(true);
    ui.pump_frame();
    assert_eq!(scroll.offset(), at);
    ui.by_role(Role::ListBoxOption)
        .name("Person 5000")
        .expect_visible();
}

type Requests = Rc<RefCell<VecDeque<(usize, Reply<u32>)>>>;

#[test]
fn a_remote_source_loads_pages_fails_and_retries() {
    let requests: Requests = Rc::default();
    let log = requests.clone();
    let source =
        remote(move |query, reply| log.borrow_mut().push_back((query.offset, reply))).page_size(20);
    let mut ui = TestApp::builder()
        .size(300, 300)
        .mount(|| list(source, |n| *n).format_label(|n| format!("Item {n}")));
    let next = |requests: &Requests| requests.borrow_mut().pop_front().unwrap();
    let busy = |ui: &mut TestApp| ui.by_role(Role::ListBox).resolve().node.is_busy();
    ui.pump_frame();
    assert!(busy(&mut ui));
    ui.expect_text("Loading…");

    next(&requests).1.fail("");
    ui.run_tasks();
    ui.expect_text("Could not load");
    ui.button("Retry").click();
    let (offset, reply) = next(&requests);
    assert_eq!(offset, 0);
    reply.page((0..20).collect(), true);
    ui.run_tasks();
    ui.expect_text("Item 0");
    assert!(!busy(&mut ui));
    assert!(requests.borrow().is_empty(), "no eager second page");

    ui.press_key(Key::Tab, NONE);
    ui.press_key(Key::End, NONE);
    ui.pump_frame();
    let (offset, reply) = next(&requests);
    assert_eq!(offset, 20);
    assert!(busy(&mut ui));
    reply.fail("Server is down");
    ui.run_tasks();
    ui.press_key(Key::End, NONE);
    ui.expect_text("Server is down");
    ui.button("Retry").click();
    let (offset, reply) = next(&requests);
    assert_eq!(offset, 20);
    reply.page((20..30).collect(), false);
    ui.run_tasks();
    // The focus was on the button, which is gone.
    ui.press_key(Key::Tab, NONE);
    ui.press_key(Key::End, NONE);
    ui.by_role(Role::ListBoxOption)
        .name("Item 29")
        .expect_selected();
    assert!(requests.borrow().is_empty());
}

#[test]
fn empty_loading_and_failed_views_can_be_replaced() {
    let rows = signal(Vec::<u32>::new());
    let ui = TestApp::builder().mount(|| list(rows, |n| *n));
    let mut ui = ui;
    ui.expect_text("No items");
    let requests: Requests = Rc::default();
    let log = requests.clone();
    let source = remote(move |_, reply| log.borrow_mut().push_back((0, reply)));
    let mut ui = TestApp::builder().mount(|| {
        list(source, |n: &u32| *n)
            .empty(|| label("Nothing here"))
            .loading(|| label("Fetching"))
            .failed(|message, retry| button(message).on_click(move || retry()))
    });
    ui.pump_frame();
    ui.expect_text("Fetching");
    requests.borrow_mut().pop_front().unwrap().1.fail("Broke");
    ui.run_tasks();
    ui.button("Broke").click();
    requests
        .borrow_mut()
        .pop_front()
        .unwrap()
        .1
        .page(vec![], false);
    ui.run_tasks();
    ui.expect_text("Nothing here");
}

#[test]
fn virtual_list_of_a_count_builds_few_and_scrolls_by_keyboard() {
    let (built, builds) = counter();
    let scroll = scroll_handle();
    let mut ui = TestApp::builder().size(300, 200).mount(|| {
        virtual_list(100_000usize, move |i| {
            builds.set(builds.get() + 1);
            label(format!("Line {i}")).height(20)
        })
        .scroll_handle(scroll)
    });
    assert!(built.get() <= 16, "{}", built.get());
    let first = built.get();
    ui.pump_frame();
    assert_eq!(built.get(), first, "idle");
    ui.press_key(Key::Tab, NONE);
    ui.press_key(Key::Down, NONE);
    assert!(scroll.offset().y > 0.);
    ui.press_key(Key::End, NONE);
    ui.expect_text("Line 99999");
    let bottom = ui.by_text("Line 99999").bounds();
    assert!((bottom.y1 - 200.).abs() < 1., "{bottom:?}");
    ui.press_key(Key::Home, NONE);
    ui.expect_text("Line 0");
    ui.press_key(Key::PageDown, NONE);
    assert_eq!(scroll.offset().y, 200.);
    assert!(built.get() < 100, "{}", built.get());
}

#[test]
fn virtual_list_keys_keep_views_and_state_with_their_item() {
    let rows = signal(vec![1u32, 2, 3]);
    let (built, builds) = counter();
    let mut ui = TestApp::builder().size(300, 300).mount(|| {
        virtual_list(rows, move |row| {
            builds.set(builds.get() + 1);
            let clicks = signal(0);
            let id = row.with(|n| *n);
            button(move || format!("{id}: {}", clicks.get()))
                .on_click(move || clicks.update(|c| *c += 1))
        })
        .key(|n| *n)
    });
    ui.button("2: 0").click();
    rows.update(|r| r.insert(0, 9));
    ui.pump_frame();
    ui.button("2: 1").expect_visible();
    assert_eq!(built.get(), 4);
    assert!(ui.button("9: 0").bounds().y0 < ui.button("1: 0").bounds().y0);
    rows.update(|r| r.retain(|&n| n != 2));
    ui.pump_frame();
    ui.button("2: 1").expect_hidden();
}

#[test]
fn virtual_list_without_keys_updates_in_place() {
    let rows = signal(vec!["a".to_owned(), "b".to_owned()]);
    let (built, builds) = counter();
    let mut ui = TestApp::builder().mount(|| {
        virtual_list(rows, move |row| {
            builds.set(builds.get() + 1);
            label(move || row.with(String::clone))
        })
    });
    rows.update(|r| r[1] = "c".into());
    ui.pump_frame();
    ui.expect_text("c");
    rows.update(|r| r.truncate(1));
    ui.pump_frame();
    ui.expect_text("a");
    assert_eq!(built.get(), 2);
}

#[test]
fn a_horizontal_virtual_list_scrolls_sideways() {
    let scroll = scroll_handle();
    let mut ui = TestApp::builder().size(300, 80).mount(|| {
        virtual_list(10_000usize, |i| label(format!("C{i}")).width(60))
            .horizontal()
            .scroll_handle(scroll)
    });
    let a = ui.by_text("C0").bounds();
    let b = ui.by_text("C1").bounds();
    assert_eq!((b.x0 - a.x0, a.y0), (60., b.y0));
    ui.wheel_at(Point::new(100., 40.), 0., -2.);
    assert!(scroll.offset().x > 0. && scroll.offset().y == 0.);
}

#[test]
fn a_virtual_grid_fills_the_width_and_reflows() {
    let rows = signal((0..100_000u32).collect::<Vec<_>>());
    let (built, builds) = counter();
    let mut ui = TestApp::builder().size(400, 300).mount(|| {
        virtual_grid(rows, 90., 40., move |row| {
            builds.set(builds.get() + 1);
            button(format!("Cell {}", row.with(|n| *n)))
        })
        .gap(8.)
        .accessible_label("Cells")
    });
    let y = |ui: &mut TestApp, n: u32| ui.button(&format!("Cell {n}")).bounds().y0;
    assert_eq!(y(&mut ui, 0), y(&mut ui, 3));
    assert!(y(&mut ui, 4) > y(&mut ui, 0));
    assert!(built.get() <= 40, "{}", built.get());
    ui.resize(200, 300);
    assert!(y(&mut ui, 2) > y(&mut ui, 0));
    assert_eq!(y(&mut ui, 0), y(&mut ui, 1));
    ui.assert_accessible();
}

#[test]
fn accessibility_actions_select_a_row() {
    let rows = people(3);
    let selected = signal(None::<u32>);
    let mut ui = TestApp::builder().mount(|| {
        list(rows, |p| p.id)
            .label(|p| &p.name)
            .selected(selected)
            .accessible_label("People")
    });
    ui.by_role(Role::ListBoxOption)
        .name("Person 2")
        .perform(Action::Click);
    assert_eq!(selected.get(), Some(2));
    ui.assert_accessible();
}

#[test]
fn choosing_may_change_the_source_at_once() {
    use sagui::core::reactive::Effect;
    let rows = signal(vec![1u32, 2, 3]);
    let selected = signal(None::<u32>);
    let many = signal(Vec::<u32>::new());
    let mut ui = TestApp::builder().size(300, 500).mount(|| {
        Effect::new(move || {
            if selected.get() == Some(2) {
                rows.update(|r| r.push(4));
            }
        });
        Effect::new(move || {
            if many.with(|m| m.len()) == 2 {
                rows.update(|r| r.push(5));
            }
        });
        col![
            list(rows, |n| *n)
                .format_label(u32::to_string)
                .selected(selected)
                .height(200),
            list(rows, |n| *n)
                .format_label(|n| format!("m{n}"))
                .selected_many(many)
                .height(200),
        ]
    });
    ui.by_role(Role::ListBoxOption).name("2").click();
    ui.expect_text("4");
    ui.by_role(Role::ListBoxOption).name("m1").click();
    ui.press_key(Key::Down, Modifiers::SHIFT);
    ui.expect_text("m5");
}

#[test]
fn a_virtual_list_reads_memos_and_remote_sources() {
    use sagui::core::reactive::Memo;
    let count = signal(2u32);
    let requests: Requests = Rc::default();
    let log = requests.clone();
    let source = remote(move |query, reply| log.borrow_mut().push_back((query.offset, reply)));
    let mut ui = TestApp::builder().size(300, 400).mount(|| {
        let doubled = Memo::new(move || (0..count.get()).map(|n| n * 2).collect::<Vec<_>>());
        col![
            virtual_list(doubled, |row| label(move || format!(
                "memo {}",
                row.with(|n| *n)
            )))
            .height(100),
            virtual_list(source, |row| label(move || format!(
                "far {}",
                row.with(|n| *n)
            )))
            .height(100),
        ]
    });
    count.set(3);
    ui.pump_frame();
    ui.expect_text("memo 4");
    let (offset, reply) = requests.borrow_mut().pop_front().unwrap();
    assert_eq!(offset, 0);
    reply.page(vec![7u32], false);
    ui.run_tasks();
    ui.expect_text("far 7");
}

#[test]
fn a_virtual_view_of_a_remote_source_shows_its_states() {
    let requests: Requests = Rc::default();
    let log = requests.clone();
    let source = remote(move |_, reply| log.borrow_mut().push_back((0, reply)));
    let grid_log = requests.clone();
    let grid = remote(move |_, reply| grid_log.borrow_mut().push_back((0, reply)));
    let mut ui = TestApp::builder().size(300, 400).mount(|| {
        col![
            virtual_list(source, |row| label(move || format!(
                "Item {}",
                row.with(|n: &u32| *n)
            )))
            .height(150),
            virtual_grid(grid, 80., 30., |row| label(move || format!(
                "Cell {}",
                row.with(|n: &u32| *n)
            )))
            .loading(|| label("Fetching"))
            .empty(|| label("Bare"))
            .failed(|message, retry| button(message).on_click(move || retry()))
            .height(150),
        ]
    });
    ui.pump_frame();
    ui.expect_text("Loading…");
    ui.expect_text("Fetching");
    let next = || requests.borrow_mut().pop_front().unwrap().1;
    next().fail("");
    next().fail("Broke");
    ui.run_tasks();
    ui.expect_text("Could not load");
    ui.button("Retry").click();
    next().page(vec![], false);
    ui.run_tasks();
    ui.expect_text("No items");
    ui.button("Broke").click();
    next().page(vec![], false);
    ui.run_tasks();
    ui.expect_text("Bare");
}

#[test]
fn scroll_to_key_reveals_items_of_virtual_views() {
    let scroll = scroll_handle();
    let grid = scroll_handle();
    let rows = signal((0..5000u32).collect::<Vec<_>>());
    let mut ui = TestApp::builder().size(300, 400).mount(|| {
        col![
            virtual_list(rows, |row| label(move || format!(
                "Item {}",
                row.with(|n| *n)
            )))
            .key(|n| *n)
            .scroll_handle(scroll)
            .height(150),
            virtual_grid(5000usize, 100., 30., |i| label(format!("Cell {i}")))
                .key(|i| *i)
                .scroll_handle(grid)
                .height(150),
        ]
    });
    scroll.scroll_to_key(4000u32);
    grid.scroll_to_key(3000usize);
    ui.pump_frame();
    ui.expect_text("Item 4000");
    ui.expect_text("Cell 3000");
}

#[test]
fn several_can_be_chosen_into_a_set() {
    let many = signal(std::collections::HashSet::from([1u32]));
    let rows = people(5);
    let mut ui = TestApp::builder()
        .size(300, 400)
        .mount(|| list(rows, |p| p.id).label(|p| &p.name).selected_many(many));
    let at = ui
        .by_role(Role::ListBoxOption)
        .name("Person 3")
        .bounds()
        .center();
    ui.click_at_with_modifiers(at, Modifiers::CTRL);
    assert_eq!(many.get(), [1, 3].into());
    rows.update(|all| all.retain(|p| p.id != 1));
    ui.pump_frame();
    assert_eq!(many.get(), [3].into(), "a removed item leaves the set");
}

mod folding {
    use super::*;

    const TALL: f64 = 600.;

    fn teams(
        selected: RwSignal<Option<u32>>,
        rows: RwSignal<Vec<Person>>,
        hide: RwSignal<bool>,
    ) -> TestApp {
        TestApp::builder().size(300, TALL as u32).mount(move || {
            list(rows, |p| p.id)
                .label(|p| &p.name)
                .group_by(|p| p.team)
                .collapsible_groups()
                .filter(move |p| !hide.get() || p.id % 2 == 0)
                .selected(selected)
                .accessible_label("Teams")
        })
    }

    fn app() -> TestApp {
        teams(signal(None), people(6), signal(false))
    }

    fn header(ui: &mut TestApp, name: &str) -> bool {
        ui.by_role(Role::Button)
            .name(name)
            .resolve()
            .node
            .is_expanded()
            .expect("an expanded state")
    }

    fn click(ui: &mut TestApp, name: &str) {
        ui.by_role(Role::Button).name(name).click();
    }

    const RED: [&str; 3] = ["Person 0", "Person 1", "Person 2"];
    const BLUE: [&str; 3] = ["Person 3", "Person 4", "Person 5"];

    #[test]
    fn a_header_click_closes_and_opens_its_group() {
        let mut ui = app();
        assert!(
            header(&mut ui, "Red") && header(&mut ui, "Blue"),
            "open at start"
        );
        click(&mut ui, "Red");
        assert!(!header(&mut ui, "Red"));
        assert_eq!(options(&mut ui), BLUE);
        click(&mut ui, "Blue");
        assert_eq!(options(&mut ui), [""; 0]);
        assert!(
            !header(&mut ui, "Blue"),
            "headers stay with nothing to list"
        );
        assert!(ui.text_runs().iter().all(|run| run.text != "No items"));
        click(&mut ui, "Red");
        assert_eq!(options(&mut ui), RED);
        ui.assert_accessible();
    }

    #[test]
    fn headers_are_reached_and_folded_from_the_keyboard() {
        let selected = signal(None);
        let mut ui = teams(selected, people(6), signal(false));
        ui.press_key(Key::Tab, NONE);
        ui.press_key(Key::Down, NONE);
        ui.press_key(Key::Home, NONE);
        ui.press_key(Key::Left, NONE);
        assert!(!header(&mut ui, "Red"), "Home is the first header");
        ui.press_key(Key::Left, NONE);
        assert!(!header(&mut ui, "Red"));
        ui.press_key(Key::Right, NONE);
        assert!(header(&mut ui, "Red"));
        ui.press_key(Key::Enter, NONE);
        assert!(!header(&mut ui, "Red"));
        // Down from a closed header is the next one, then its rows.
        ui.press_key(Key::Down, NONE);
        ui.press_key(Key::Space, NONE);
        assert!(!header(&mut ui, "Blue"));
        ui.press_key(Key::Space, NONE);
        ui.press_key(Key::Down, NONE);
        assert_eq!(selected.get(), Some(3));
        ui.press_key(Key::Up, NONE);
        ui.press_key(Key::Up, NONE);
        ui.press_key(Key::Enter, NONE);
        assert!(header(&mut ui, "Red"));
        assert_eq!(selected.get(), Some(3), "headers do not select");
        ui.press_key(Key::Down, NONE);
        assert_eq!(selected.get(), Some(0));
        // Past the last row of a group is the next header.
        for _ in 0..3 {
            ui.press_key(Key::Down, NONE);
        }
        assert_eq!(selected.get(), Some(2));
        ui.press_key(Key::Left, NONE);
        assert!(!header(&mut ui, "Blue"));
    }

    #[test]
    fn the_state_follows_the_group_name_and_keeps_the_selection() {
        let selected = signal(Some(1));
        let rows = people(6);
        let hide = signal(false);
        let mut ui = teams(selected, rows, hide);
        click(&mut ui, "Red");
        assert_eq!(selected.get(), Some(1), "a hidden row stays selected");
        // A filter and new items leave it closed.
        hide.set(true);
        ui.pump_frame();
        assert!(!header(&mut ui, "Red"));
        assert_eq!(options(&mut ui), ["Person 4"]);
        hide.set(false);
        rows.update(|rows| rows.reverse());
        ui.pump_frame();
        assert!(!header(&mut ui, "Red"));
        click(&mut ui, "Red");
        let row = ui.by_role(Role::ListBoxOption).name("Person 1").resolve();
        assert_eq!(row.node.is_selected(), Some(true));
    }

    #[test]
    fn a_stuck_header_folds_and_stays_put() {
        let mut ui = TestApp::builder().size(300, 200).mount(|| {
            list(people(100), |p| p.id)
                .label(|p| &p.name)
                .group_by(|p| p.team)
                .collapsible_groups()
        });
        ui.wheel_at(Point::new(100., 100.), 0., -20.);
        ui.pump_frame();
        let stuck = ui.by_role(Role::Button).name("Red").bounds();
        assert!(stuck.y0 < 10., "stuck at the top: {stuck:?}");
        ui.by_role(Role::Button).name("Red").click();
        assert_eq!(ui.by_role(Role::Button).name("Red").bounds(), stuck);
        let below = ui.by_role(Role::Button).name("Blue").bounds();
        assert_eq!(below.y0, stuck.y1, "the next group follows at once");
        assert!(options(&mut ui).contains(&"Person 50".to_owned()));
    }

    #[test]
    fn without_the_option_headers_are_only_headings() {
        let ui = TestApp::builder().size(300, 600).mount(|| {
            list(people(6), |p| p.id)
                .label(|p| &p.name)
                .group_by(|p| p.team)
        });
        assert!(ui.semantics().iter().all(|n| n.node.role() != Role::Button));
    }

    #[test]
    fn a_header_with_the_keyboard_is_what_assistive_technology_follows() {
        let mut ui = app();
        ui.press_key(Key::Tab, NONE);
        ui.press_key(Key::Down, NONE);
        let header = ui.by_role(Role::Button).name("Red").resolve().id;
        assert_eq!(ui.accessibility_tree().focus, header);
    }

    #[test]
    fn a_closed_group_of_a_remote_source_asks_for_no_more() {
        type Asked = Rc<RefCell<VecDeque<(Query, Reply<u32>)>>>;
        let asked: Asked = Rc::default();
        let log = asked.clone();
        let mut ui = TestApp::builder().size(300, 320).mount(|| {
            let source =
                remote(move |query, reply| log.borrow_mut().push_back((query, reply))).page_size(4);
            list(source, |n| *n)
                .label(|_| "x")
                .group_by(|n| if *n < 2 { "Low" } else { "High" })
                .collapsible_groups()
        });
        let (_, reply) = asked.borrow_mut().pop_front().expect("a first page");
        reply.page(vec![0, 1, 2, 3], false);
        ui.run_tasks();
        ui.by_role(Role::Button).name("High").click();
        ui.pump_frame();
        assert_eq!(options(&mut ui).len(), 2);
        assert!(asked.borrow().is_empty());
        ui.by_role(Role::Button).name("High").click();
        assert_eq!(options(&mut ui).len(), 4);
    }
}

mod sliding {
    use super::*;
    use sagui::core::render::RenderCommand;
    use std::time::Duration;

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    fn app(count: u32, views: bool, hide: RwSignal<bool>) -> TestApp {
        TestApp::builder()
            .size(300, 500)
            .reduced_motion(false)
            .mount(move || {
                let people = list(people(count), |p| p.id)
                    .label(|p| &p.name)
                    .group_by(|p| p.team)
                    .collapsible_groups()
                    .filter(move |p| !hide.get() || p.id % 2 == 0);
                if views {
                    people.item(|person| label(move || person.with(|p| p.name.clone())))
                } else {
                    people
                }
            })
    }

    /// Where a line of text was last painted, if it was.
    fn drawn(ui: &TestApp, text: &str) -> Option<f64> {
        ui.commands().iter().find_map(|c| match c {
            RenderCommand::DrawText {
                text: found,
                origin,
                ..
            } if found == text => Some(origin.y),
            _ => None,
        })
    }

    fn toggle(ui: &mut TestApp, name: &str) {
        ui.by_role(Role::Button).name(name).click();
        ui.pump_frame();
    }

    fn check(views: bool) {
        let mut ui = app(10, views, signal(false));
        let open = ["Person 0", "Person 5", "Blue"].map(|t| drawn(&ui, t).unwrap());
        toggle(&mut ui, "Red");
        assert_eq!(options(&mut ui)[0], "Person 5", "closed at once");
        ui.advance_time(ms(60));
        assert!(ui.is_animating());
        let row = drawn(&ui, "Person 0").expect("the leaving row is still painted");
        assert!(row < open[0], "going up: {row}");
        let blue = drawn(&ui, "Blue").unwrap();
        let closed_blue = ui.by_role(Role::Button).name("Blue").bounds().y0;
        assert!(blue < open[2] && ui.by_role(Role::Button).name("Blue").bounds().y0 == closed_blue);
        let below = drawn(&ui, "Person 5").unwrap();
        assert!(below < open[1] && below > blue);
        ui.advance_time(ms(200));
        assert!(!ui.is_animating());
        assert_eq!(drawn(&ui, "Person 0"), None);
        let shut = ["Person 5", "Blue"].map(|t| drawn(&ui, t).unwrap());
        assert!(shut[0] < below && shut[1] < blue);

        toggle(&mut ui, "Red");
        assert_eq!(options(&mut ui).len(), 10, "open at once");
        ui.advance_time(ms(60));
        let row = drawn(&ui, "Person 0").expect("the arriving row");
        assert!(row < open[0], "coming down: {row}");
        let below = drawn(&ui, "Person 5").unwrap();
        assert!(below > shut[0] && below < open[1], "{below}");
        ui.advance_time(ms(200));
        assert!(!ui.is_animating());
        assert_eq!(drawn(&ui, "Person 0"), Some(open[0]));
        assert_eq!(drawn(&ui, "Person 5"), Some(open[1]));
    }

    #[test]
    fn a_group_slides_shut_and_open() {
        check(false);
    }

    #[test]
    fn rows_with_their_own_views_slide_too() {
        check(true);
    }

    #[test]
    fn a_group_longer_than_the_view_slides_what_is_in_sight() {
        for views in [false, true] {
            let mut ui = app(200, views, signal(false));
            let first = drawn(&ui, "Person 1").unwrap();
            toggle(&mut ui, "Red");
            ui.advance_time(ms(40));
            assert!(drawn(&ui, "Person 1").unwrap() < first);
            assert!(drawn(&ui, "Blue").unwrap() > first, "not there yet");
            ui.advance_time(ms(200));
            toggle(&mut ui, "Red");
            ui.advance_time(ms(40));
            assert!(drawn(&ui, "Blue").is_some(), "the heading on its way out");
            ui.advance_time(ms(200));
            assert_eq!(drawn(&ui, "Blue"), None);
            assert_eq!(drawn(&ui, "Person 1"), Some(first));
        }
    }

    #[test]
    fn a_stuck_header_stays_while_its_rows_leave() {
        let mut ui = app(100, false, signal(false));
        ui.wheel_at(Point::new(100., 100.), 0., -20.);
        ui.pump_frame();
        let stuck = drawn(&ui, "Red").unwrap();
        toggle(&mut ui, "Red");
        ui.advance_time(ms(60));
        assert!(ui.is_animating());
        assert_eq!(drawn(&ui, "Red"), Some(stuck));
    }

    #[test]
    fn a_repeated_key_and_new_data_do_not_wait() {
        let hide = signal(false);
        let mut ui = app(10, false, hide);
        ui.press_key(Key::Tab, NONE);
        ui.press_key(Key::Down, NONE);
        ui.press_key(Key::Enter, NONE);
        ui.pump_frame();
        assert!(ui.is_animating());
        ui.press_key(Key::Enter, NONE);
        ui.pump_frame();
        ui.advance_time(ms(1));
        assert!(!ui.is_animating(), "a repeated key");
        ui.press_key(Key::Enter, NONE);
        ui.pump_frame();
        ui.advance_time(ms(20));
        assert!(ui.is_animating());
        hide.set(true);
        ui.pump_frame();
        ui.advance_time(ms(1));
        assert!(!ui.is_animating(), "filtered");
        assert_eq!(drawn(&ui, "Person 0"), None);
    }

    #[test]
    fn the_same_header_clicked_mid_slide_turns_round_from_there() {
        let mut ui = app(10, false, signal(false));
        let open = drawn(&ui, "Person 5").unwrap();
        toggle(&mut ui, "Red");
        ui.advance_time(ms(60));
        let mid = drawn(&ui, "Person 5").unwrap();
        assert!(mid < open);
        toggle(&mut ui, "Red");
        let turned = drawn(&ui, "Person 5").unwrap();
        assert!((turned - mid).abs() < 1., "no jump: {mid} then {turned}");
        assert!(ui.is_animating());
        ui.advance_time(ms(40));
        let back = drawn(&ui, "Person 5").unwrap();
        assert!(back > turned && back <= open, "{turned} {back}");
        ui.advance_time(ms(200));
        assert_eq!(drawn(&ui, "Person 5"), Some(open));
        assert!(!ui.is_animating());
    }

    #[test]
    fn reduced_motion_is_instant() {
        let mut ui = TestApp::builder().size(300, 500).mount(|| {
            list(people(10), |p| p.id)
                .label(|p| &p.name)
                .group_by(|p| p.team)
                .collapsible_groups()
        });
        toggle(&mut ui, "Red");
        assert!(!ui.is_animating());
        assert_eq!(drawn(&ui, "Person 0"), None);
    }
}

mod searching {
    use super::*;

    const CITIES: [&str; 6] = [
        "Santos",
        "São Paulo",
        "Recife",
        "Porto",
        "Salvador",
        "Natal",
    ];

    fn app(text: RwSignal<String>, long: RwSignal<bool>) -> TestApp {
        TestApp::builder().size(300, 500).mount(move || {
            list(signal(CITIES.to_vec()), |c| *c)
                .format_label(|c| c.to_string())
                .group_by(|c| if c.starts_with('S') { "S" } else { "Other" })
                .collapsible_groups()
                .filter(move |c| !long.get() || c.len() > 6)
                .filter_text(move || text.get())
        })
    }

    fn expanded(ui: &mut TestApp, name: &str) -> bool {
        let header = ui.by_role(Role::Button).name(name).resolve();
        header.node.is_expanded().unwrap()
    }

    #[test]
    fn the_text_matches_without_case_or_accents_and_is_marked() {
        let text = signal(String::new());
        let long = signal(false);
        let mut ui = app(text, long);
        text.set("SAO".into());
        ui.pump_frame();
        assert_eq!(options(&mut ui), ["São Paulo"]);
        assert!(
            ui.text_runs().iter().any(|run| run.text == "São"),
            "the match is drawn on its own"
        );
        // Both filters apply.
        text.set("sa".into());
        ui.pump_frame();
        assert_eq!(options(&mut ui), ["Santos", "São Paulo", "Salvador"]);
        long.set(true);
        ui.pump_frame();
        assert_eq!(options(&mut ui), ["São Paulo", "Salvador"]);
        text.set("zz".into());
        ui.pump_frame();
        ui.expect_text("No items");
    }

    #[test]
    fn closed_groups_show_their_matches_and_close_again() {
        let text = signal(String::new());
        let mut ui = app(text, signal(false));
        ui.by_role(Role::Button).name("S").click();
        ui.by_role(Role::Button).name("Other").click();
        assert_eq!(options(&mut ui), [""; 0]);
        text.set("r".into());
        ui.pump_frame();
        assert!(expanded(&mut ui, "Other") && expanded(&mut ui, "S"));
        // Groups come in the order their first match does.
        assert_eq!(options(&mut ui), ["Recife", "Porto", "Salvador"]);
        // Nothing to close while searching.
        ui.by_role(Role::Button).name("Other").click();
        assert_eq!(options(&mut ui), ["Recife", "Porto", "Salvador"]);
        text.set(String::new());
        ui.pump_frame();
        assert!(!expanded(&mut ui, "Other") && !expanded(&mut ui, "S"));
        assert_eq!(options(&mut ui), [""; 0]);
    }

    #[test]
    fn a_new_text_scrolls_to_the_top() {
        let text = signal(String::new());
        let mut ui = TestApp::builder().size(300, 200).mount(|| {
            list(signal((0..100).collect::<Vec<u32>>()), |n| *n)
                .format_label(|n| format!("Item {n}"))
                .filter_text(text)
        });
        ui.by_role(Role::ListBox).wheel(0., -600.);
        ui.advance_time(std::time::Duration::from_secs(1));
        assert!(!options(&mut ui).contains(&"Item 1".to_owned()));
        text.set("item".into());
        ui.pump_frame();
        assert_eq!(options(&mut ui)[0], "Item 0");
    }

    #[test]
    fn a_new_text_goes_to_a_remote_source() {
        type Asked = Rc<RefCell<VecDeque<(Query, Reply<u32>)>>>;
        let asked: Asked = Rc::default();
        let log = asked.clone();
        let text = signal(String::new());
        let mut ui = TestApp::builder().size(300, 320).mount(|| {
            let source = remote(move |query, reply| log.borrow_mut().push_back((query, reply)));
            list(source, |n| *n)
                .format_label(|n| format!("Item {n}"))
                .filter_text(text)
        });
        asked
            .borrow_mut()
            .pop_front()
            .unwrap()
            .1
            .page(vec![1], false);
        ui.run_tasks();
        text.set("ab".into());
        ui.pump_frame();
        ui.advance_time(std::time::Duration::from_secs(1));
        assert_eq!(asked.borrow().back().unwrap().0.text, "ab");
    }
}

#[test]
fn a_header_the_keyboard_reaches_is_scrolled_into_sight() {
    let mut ui = TestApp::builder().size(300, 200).mount(|| {
        list(people(40), |p| p.id)
            .label(|p| &p.name)
            .group_by(|p| p.team)
            .collapsible_groups()
    });
    ui.press_key(Key::Tab, NONE);
    // The first header, twenty rows, the second header.
    for _ in 0..22 {
        ui.press_key(Key::Down, NONE);
    }
    ui.pump_frame();
    let header = ui.by_role(Role::Button).name("Blue").bounds();
    assert!(header.height() > 20. && header.y1 <= 200., "{header:?}");
    ui.press_key(Key::Enter, NONE);
    assert_eq!(
        ui.by_role(Role::Button)
            .name("Blue")
            .resolve()
            .node
            .is_expanded(),
        Some(false)
    );
}

#[test]
fn a_heading_that_closes_is_tall_enough_to_tap() {
    use sagui::core::style::{Density, Theme};
    let mut ui = TestApp::builder()
        .size(300, 300)
        .theme(Theme::sagui().density(Density::Touch))
        .mount(|| {
            list(people(6), |p| p.id)
                .label(|p| &p.name)
                .group_by(|p| p.team)
                .collapsible_groups()
        });
    let header = ui.by_role(Role::Button).name("Red").bounds();
    assert!(header.height() >= 44., "{header:?}");
}

#[test]
fn check_boxes_tick_rows_by_click_tap_space_and_range() {
    use sagui::core::accesskit::Toggled;
    let many = signal(Vec::<u32>::new());
    let mut ui = TestApp::builder().size(300, 400).mount(|| {
        list(people(6), |p| p.id)
            .label(|p| &p.name)
            .selected_many(many)
            .checkboxes()
            .row_menu(|_| vec![MenuItem::action("Open", |_| {})])
    });
    let center =
        |ui: &mut TestApp, name: &str| ui.by_role(Role::ListBoxOption).name(name).bounds().center();
    let toggled = |ui: &mut TestApp, name: &str| {
        ui.by_role(Role::ListBoxOption)
            .name(name)
            .resolve()
            .node
            .toggled()
    };
    assert_eq!(toggled(&mut ui, "Person 1"), Some(Toggled::False));
    ui.by_role(Role::ListBoxOption).name("Person 1").click();
    let at = center(&mut ui, "Person 3");
    ui.touch(TouchPhase::Started, 1, at);
    ui.touch(TouchPhase::Ended, 1, at);
    assert_eq!(many.get(), [1, 3]);
    assert_eq!(toggled(&mut ui, "Person 1"), Some(Toggled::True));
    ui.by_role(Role::ListBoxOption).name("Person 1").click();
    assert_eq!(many.get(), [3]);
    let at = center(&mut ui, "Person 5");
    ui.click_at_with_modifiers(at, Modifiers::SHIFT);
    assert_eq!(many.get(), [3, 1, 2, 4, 5], "the range is added");
    // Arrows only move, Space ticks, and a menu leaves the ticks alone.
    ui.press_key(Key::Home, NONE);
    assert_eq!(many.get().len(), 5);
    ui.press_key(Key::Space, NONE);
    assert!(many.get().contains(&0));
    ui.press_key(Key::Space, NONE);
    assert!(!many.get().contains(&0));
    let at = center(&mut ui, "Person 0");
    ui.right_click_at(at);
    assert_eq!(many.get().len(), 5);
}

#[test]
fn check_boxes_need_several_to_choose() {
    let one = signal(None::<u32>);
    let mut ui = TestApp::builder().size(300, 400).mount(|| {
        list(people(3), |p| p.id)
            .label(|p| &p.name)
            .selected(one)
            .checkboxes()
    });
    let option = ui.by_role(Role::ListBoxOption).name("Person 1").resolve();
    assert_eq!(option.node.toggled(), None);
}

#[test]
fn rows_added_or_removed_above_do_not_move_what_is_read() {
    let items = signal((100..200).collect::<Vec<u32>>());
    let handle = scroll_handle();
    let mut ui = TestApp::builder().size(300, 200).mount(|| {
        list(items, |n| *n)
            .format_label(|n| format!("item {n}"))
            .row_height(|_| 20.)
            .scroll_handle(handle)
    });
    handle.set(Point::new(0., 405.));
    ui.pump_frame();
    let at = |ui: &mut TestApp| ui.by_role(Role::ListBoxOption).name("item 120").bounds().y0;
    let before = at(&mut ui);
    items.update(|items| items.splice(0..0, 0..3).for_each(drop));
    ui.pump_frame();
    assert_eq!(at(&mut ui), before);
    assert_eq!(handle.offset().y, 465.);
    items.update(|items| items.retain(|&n| !(100..110).contains(&n)));
    ui.pump_frame();
    assert_eq!(at(&mut ui), before);
}

#[test]
fn a_group_opened_at_the_top_of_a_scrolled_list_shows_its_rows() {
    let scroll = signal(None);
    let mut ui = TestApp::builder().size(300, 200).mount(|| {
        let handle = scroll_handle();
        scroll.set(Some(handle));
        list(signal((0..60u32).collect::<Vec<_>>()), |n| *n)
            .format_label(|n| format!("Item {n}"))
            .group_by(|n| ["A", "B", "C"][*n as usize / 20])
            .collapsible_groups()
            .scroll_handle(handle)
    });
    let header = |ui: &mut TestApp, name: &str| ui.by_role(Role::Button).name(name).bounds();
    let item = |ui: &mut TestApp| ui.by_role(Role::ListBoxOption).name("Item 0").bounds();
    let (top, row) = (header(&mut ui, "A"), item(&mut ui).height());
    // Close B, then scroll until its header is where A's was.
    // Scroll B's header into sight, close it, then put it where A's was.
    let handle = scroll.get().unwrap();
    let by = top.height() + 20. * row;
    handle.set(Point::new(0., by - 100.));
    ui.pump_frame();
    ui.by_role(Role::Button).name("B").click();
    ui.advance_time(std::time::Duration::from_secs(1));
    handle.set(Point::new(0., by));
    ui.advance_time(std::time::Duration::from_secs(1));
    let at = header(&mut ui, "B");
    assert!((at.y0 - top.y0).abs() < 1., "{at:?} {top:?}");
    ui.by_role(Role::Button).name("B").click();
    ui.advance_time(std::time::Duration::from_secs(1));
    assert_eq!(
        header(&mut ui, "B"),
        at,
        "the header stays under the pointer"
    );
    ui.expect_text("Item 20");
}
