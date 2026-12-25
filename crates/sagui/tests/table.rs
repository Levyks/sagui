//! The data table from the outside: what a user and an application see.
#![cfg(feature = "headless")]
use sagui::{
    core::{
        accesskit::{Role, SortDirection},
        touch::TouchPhase,
    },
    headless::{TestApp, TestHarness},
    prelude::*,
};
use std::{cell::RefCell, collections::HashSet, rc::Rc};

#[derive(Clone)]
struct Order {
    id: u32,
    customer: String,
    total: u32,
    city: &'static str,
}

fn orders(count: u32) -> RwSignal<Vec<Order>> {
    let names = ["Ada", "Bob", "Cyd", "Dee", "Eve", "Fay"];
    signal(
        (0..count)
            .map(|id| Order {
                id,
                customer: match names.get(id as usize) {
                    Some(name) => (*name).to_owned(),
                    None => format!("Customer {id}"),
                },
                total: (id * 37) % 101,
                city: if id % 2 == 0 { "Recife" } else { "Olinda" },
            })
            .collect(),
    )
}

fn customer() -> Column<Order> {
    Column::text("Customer", |o: &Order| &o.customer)
}
fn total() -> Column<Order> {
    Column::number("Total", |o: &Order| o.total)
}
fn city() -> Column<Order> {
    Column::text("City", |o: &Order| o.city)
}

fn header(ui: &mut TestApp, name: &str) -> Rect {
    ui.by_role(Role::ColumnHeader).name(name).bounds()
}

fn row_names(ui: &TestHarness) -> Vec<String> {
    let mut rows: Vec<_> = ui
        .semantics()
        .into_iter()
        .filter(|n| n.node.role() == Role::Row)
        .map(|n| (n.bounds.y0, n.node.label().unwrap_or("").to_owned()))
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|r| r.1).collect()
}

fn ctrl() -> Modifiers {
    Modifiers::CTRL
}

#[test]
fn sort_is_read_set_and_extended_with_shift() {
    let rows = orders(4);
    let state = table_state();
    let mut ui = TestApp::builder().size(500, 300).mount(|| {
        table(rows, |o: &Order| o.id)
            .columns([customer(), total(), city()])
            .state(state)
            .accessible_label("Orders")
    });
    ui.by_role(Role::ColumnHeader).name("City").click();
    let at = header(&mut ui, "Total").center();
    ui.click_at_with_modifiers(at, Modifiers::SHIFT);
    let sort = state.sort();
    assert_eq!(
        sort.iter()
            .map(|s| (s.column.as_str(), s.descending))
            .collect::<Vec<_>>(),
        [("City", false), ("Total", false)]
    );
    // Olinda: Bob 37, Dee 10. Recife: Ada 0, Cyd 74.
    assert_eq!(row_names(&ui), ["Dee", "Bob", "Ada", "Cyd"]);
    state.set_sort(vec![Sort::new("Total").descending()]);
    ui.pump_frame();
    assert_eq!(row_names(&ui), ["Cyd", "Bob", "Dee", "Ada"]);
    let node = ui.by_role(Role::ColumnHeader).name("Total").resolve().node;
    assert_eq!(node.sort_direction(), Some(SortDirection::Descending));
    ui.assert_accessible();
}

#[test]
fn headers_and_cells_scroll_together_and_pins_stay() {
    let rows = orders(30);
    let handle = scroll_handle();
    let mut ui = TestApp::builder().size(300, 200).mount(|| {
        table(rows, |o: &Order| o.id)
            .columns([
                customer().width(120).pin(Side::Left),
                city().width(60),
                Column::computed("Code", |o: &Order| format!("#{}", o.id)).width(200),
                total().width(60).pin(Side::Right),
            ])
            .scroll_handle(handle)
    });
    let (name, place, sum) = (
        header(&mut ui, "Customer").x0,
        header(&mut ui, "City").x1,
        header(&mut ui, "Total").x0,
    );
    ui.wheel_at(Point::new(150., 100.), -3., 0.);
    ui.pump_frame();
    assert!(handle.offset().x > 0., "no horizontal scroll");
    handle.set(Point::new(30., 0.));
    ui.pump_frame();
    let moved = handle.offset().x;
    assert_eq!(header(&mut ui, "Customer").x0, name);
    assert_eq!(header(&mut ui, "Total").x0, sum);
    assert_eq!(header(&mut ui, "City").x1, place - moved);
    let cell = ui.row("Ada").cell("Recife").bounds();
    assert!(
        cell.x0 >= name + 120. - 0.5,
        "clipped under the pin: {cell:?}"
    );
}

#[test]
fn a_scroll_handle_reaches_a_key_and_the_top() {
    let rows = orders(500);
    let handle = scroll_handle();
    let mut ui = TestApp::builder().size(400, 200).mount(|| {
        table(rows, |o: &Order| o.id)
            .columns([customer()])
            .scroll_handle(handle)
    });
    handle.scroll_to_key(400u32);
    ui.pump_frame();
    ui.pump_frame();
    ui.row("Customer 400").expect_visible();
    assert!(handle.offset().y > 0.);
    handle.scroll_to_top();
    ui.pump_frame();
    ui.row("Ada").expect_visible();
    assert_eq!(handle.offset().y, 0.);
}

#[test]
fn a_cell_input_keeps_focus_and_text_while_the_data_changes() {
    let rows = orders(20);
    let drafts = signal(String::new());
    let mut ui = TestApp::builder().size(500, 300).mount(|| {
        table(rows, |o: &Order| o.id).columns([
            customer(),
            Column::view("Note", move |row: Row<Order>| {
                let id = row.with(|o| o.id);
                let value = if id == 2 {
                    drafts
                } else {
                    signal(String::new())
                };
                text_input(value).accessible_label(format!("Note {id}"))
            }),
        ])
    });
    ui.input("Note 2").click();
    ui.type_text("he");
    let before = ui.input("Note 2").resolve().id;
    rows.update(|all| all[2].total += 1);
    ui.pump_frame();
    rows.update(|all| all[5].customer = "Zed".into());
    ui.pump_frame();
    rows.update(|all| {
        all.remove(0);
    });
    ui.pump_frame();
    ui.type_text("llo");
    assert_eq!(drafts.get(), "hello");
    assert_eq!(ui.input("Note 2").resolve().id, before);
}

#[test]
fn text_in_a_view_cell_follows_its_item() {
    let rows = orders(3);
    let mut ui = TestApp::builder().size(400, 200).mount(|| {
        table(rows, |o: &Order| o.id).columns([
            customer(),
            Column::view("Shout", |row: Row<Order>| {
                text(move || row.with(|o| o.customer.to_uppercase()))
            }),
        ])
    });
    rows.update(|all| all[1].customer = "Bea".into());
    ui.pump_frame();
    ui.expect_text("BEA");
}

fn editable(rows: RwSignal<Vec<Order>>) -> Column<Order> {
    customer().editor(move |order: &Order| {
        let id = order.id;
        let name = signal(order.customer.clone());
        CellEditor::new(text_input(name).accessible_label("Name"))
            .validate(move || {
                if name.with(|n| n.is_empty()) {
                    Err("Enter a name".into())
                } else {
                    Ok(())
                }
            })
            .on_commit(move || {
                rows.update(|all| {
                    if let Some(order) = all.iter_mut().find(|o| o.id == id) {
                        order.customer = name.get();
                    }
                })
            })
    })
}

fn editing_app(rows: RwSignal<Vec<Order>>) -> TestApp {
    TestApp::builder()
        .size(400, 300)
        .mount(|| table(rows, |o: &Order| o.id).columns([editable(rows), city()]))
}

#[test]
fn a_double_click_edits_and_enter_commits() {
    let rows = orders(3);
    let mut ui = editing_app(rows);
    ui.row("Bob").cell("Bob").double_click();
    ui.input("Name").expect_focused();
    ui.press_key(Key::End, Modifiers::empty());
    ui.type_text("by");
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(rows.with(|all| all[1].customer.clone()), "Bobby");
    ui.input("Name").expect_count(0);
    // The table has the focus again.
    ui.press_key(Key::Down, Modifiers::empty());
    ui.row("Cyd").expect_selected();
}

#[test]
fn escape_cancels_and_an_invalid_value_keeps_the_editor() {
    let rows = orders(3);
    let mut ui = editing_app(rows);
    ui.row("Bob").select();
    ui.press_key(Key::F(2), Modifiers::empty());
    ui.press_key(Key::Char('a'), ctrl());
    ui.press_key(Key::Delete, Modifiers::empty());
    ui.press_key(Key::Enter, Modifiers::empty());
    ui.input("Name").expect_focused();
    ui.expect_text("Enter a name");
    ui.press_key(Key::Escape, Modifiers::empty());
    ui.input("Name").expect_count(0);
    assert_eq!(rows.with(|all| all[1].customer.clone()), "Bob");
}

#[test]
fn tab_moves_the_editor_to_the_next_row() {
    let rows = orders(3);
    let mut ui = editing_app(rows);
    ui.row("Ada").cell("Ada").double_click();
    ui.type_text("1");
    ui.press_key(Key::Tab, Modifiers::empty());
    ui.pump_frame();
    ui.input("Name").expect_focused();
    ui.input("Name").expect_value("Bob");
    assert!(rows.with(|all| all[0].customer.contains('1')));
    ui.press_key(Key::Tab, Modifiers::SHIFT);
    ui.pump_frame();
    ui.input("Name").expect_focused();
}

#[test]
fn a_check_column_selects_ranges_and_everything() {
    let rows = orders(5);
    let chosen = signal(HashSet::<u32>::new());
    let mut ui = TestApp::builder().size(400, 300).mount(|| {
        table(rows, |o: &Order| o.id)
            .columns([Column::check(), customer()])
            .selected_many(chosen)
    });
    let check =
        |ui: &mut TestApp, name: &str| ui.by_role(Role::CheckBox).name(name).bounds().center();
    let at = check(&mut ui, "Bob");
    ui.click_at(at);
    let at = check(&mut ui, "Dee");
    ui.click_at_with_modifiers(at, Modifiers::SHIFT);
    assert_eq!(chosen.get(), HashSet::from([1, 2, 3]));
    // The check column takes the room of a box, not a share of the table.
    assert!(header(&mut ui, "Select all").width() < 50.);
    ui.by_role(Role::ColumnHeader)
        .name("Select all")
        .expect_mixed();
    ui.press_key(Key::Char('a'), ctrl());
    assert_eq!(chosen.get().len(), 5);
    ui.by_role(Role::ColumnHeader)
        .name("Select all")
        .expect_checked();
    let at = header(&mut ui, "Select all").center();
    ui.click_at(at);
    assert!(chosen.get().is_empty());
}

#[test]
fn rows_activate_offer_a_menu_and_can_be_disabled() {
    let rows = orders(4);
    let opened = Rc::new(RefCell::new(Vec::new()));
    let removed = signal(None::<u32>);
    let selected = signal(None::<u32>);
    let log = opened.clone();
    let mut ui = TestApp::builder().size(400, 300).mount(|| {
        table(rows, |o: &Order| o.id)
            .columns([customer()])
            .selected(selected)
            .disabled_if(|o: &Order| o.id == 1)
            .on_activate(move |id| log.borrow_mut().push(id))
            .row_menu(move |o: &Order| {
                let id = o.id;
                vec![MenuItem::action("Remove", move |_| removed.set(Some(id)))]
            })
    });
    ui.row("Cyd").double_click();
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(*opened.borrow(), [2, 2]);
    let at = ui.row("Bob").bounds().center();
    ui.click_at(at);
    assert_eq!(selected.get(), Some(2));
    // Arrows pass over the disabled row.
    ui.row("Ada").click();
    ui.press_key(Key::Down, Modifiers::empty());
    assert_eq!(selected.get(), Some(2));
    let at = ui.row("Dee").bounds().center();
    ui.right_click_at(at);
    assert_eq!(selected.get(), Some(3));
    ui.by_role(Role::MenuItem).name("Remove").click();
    assert_eq!(removed.get(), Some(3));
    ui.press_key(Key::F(10), Modifiers::SHIFT);
    assert!(ui.has_open_popups());
}

#[test]
fn a_divider_resizes_within_limits_and_double_click_fits() {
    let rows = orders(3);
    let state = table_state();
    let mut ui = TestApp::builder().size(600, 300).mount(|| {
        table(rows, |o: &Order| o.id)
            .columns([customer().width(300).min_width(80).max_width(320), city()])
            .state(state)
    });
    let edge = header(&mut ui, "Customer");
    let grip = Point::new(edge.x1, edge.center().y);
    ui.drag(grip, Point::new(edge.x0 + 10., grip.y));
    assert_eq!(state.width("Customer"), Some(80.));
    let edge = header(&mut ui, "Customer");
    let grip = Point::new(edge.x1, edge.center().y);
    ui.drag(grip, Point::new(grip.x + 500., grip.y));
    assert_eq!(state.width("Customer"), Some(320.));
    let edge = header(&mut ui, "Customer");
    ui.double_click_at(Point::new(edge.x1, edge.center().y));
    ui.pump_frame();
    let fitted = header(&mut ui, "Customer").width();
    assert!(fitted < 200., "fit to content gave {fitted}");
    assert!(state.sort().is_empty(), "resizing sorted");
}

#[test]
fn columns_are_moved_by_drag_and_keys_and_hidden_from_the_menu() {
    let rows = orders(3);
    let state = table_state();
    let mut ui = TestApp::builder().size(600, 300).mount(|| {
        table(rows, |o: &Order| o.id)
            .columns([customer(), total(), city()])
            .state(state)
            .configurable_columns()
    });
    let from = header(&mut ui, "City").center();
    let to = header(&mut ui, "Customer");
    ui.drag(from, Point::new(to.x0 + 10., from.y));
    assert_eq!(state.order(), ["City", "Customer", "Total"]);
    assert!(state.sort().is_empty(), "a drag sorted");

    // Up from the first row reaches the header.
    ui.row("Ada").select();
    ui.press_key(Key::Up, Modifiers::empty());
    ui.press_key(Key::Right, ctrl());
    ui.pump_frame();
    assert_eq!(state.order(), ["City", "Total", "Customer"]);

    let at = header(&mut ui, "Total").center();
    ui.right_click_at(at);
    ui.by_role(Role::MenuItemCheckBox).name("City").click();
    ui.pump_frame();
    assert_eq!(state.hidden(), ["City"]);
    ui.by_role(Role::ColumnHeader).name("City").expect_count(0);
    state.set_hidden(vec![]);
    ui.pump_frame();
    ui.by_role(Role::ColumnHeader).name("City").expect_count(1);
}

#[test]
fn cut_text_shows_whole_in_a_tooltip_and_wrapped_text_grows_the_row() {
    let long = "A very long customer name that cannot possibly fit in its column";
    let rows = orders(2);
    rows.update(|all| all[0].customer = long.into());
    let mut ui = TestApp::builder()
        .size(400, 300)
        .mount(|| table(rows, |o: &Order| o.id).columns([customer().width(100), city()]));
    let at = ui.row(long).cell(long).bounds().center();
    ui.move_to(at);
    ui.advance_time(std::time::Duration::from_millis(800));
    ui.pump_frame();
    ui.pump_frame();
    assert!(ui.has_open_popups());
    ui.move_to(Point::new(390., 290.));
    ui.pump_frame();
    assert!(!ui.has_open_popups());

    let ui = &mut TestApp::builder()
        .size(400, 300)
        .mount(|| table(rows, |o: &Order| o.id).columns([customer().width(100).wrap(), city()]));
    assert!(ui.row(long).bounds().height() > ui.row("Bob").bounds().height() * 2.);
}

#[test]
fn rows_have_their_own_heights_and_open_details() {
    let rows = orders(40);
    let mut ui = TestApp::builder().size(400, 300).mount(|| {
        table(rows, |o: &Order| o.id)
            .columns([customer()])
            .row_heights(|o: &Order| if o.id == 1 { 60. } else { 30. })
            .detail(|row: Row<Order>| {
                col![
                    text(move || row.with(|o| format!("City of {}", o.city))),
                    button("Call"),
                ]
            })
    });
    assert_eq!(ui.row("Bob").bounds().height(), 60.);
    let below = ui.row("Cyd").bounds().y0;
    ui.row("Bob").click();
    ui.press_key(Key::Right, Modifiers::empty());
    ui.pump_frame();
    let opened = ui.row("Cyd").bounds().y0;
    assert!(opened > below, "{opened} {below}");
    ui.expect_text("City of Olinda");
    ui.button("Call").click();
    ui.press_key(Key::Escape, Modifiers::empty());
    ui.press_key(Key::Left, Modifiers::empty());
    ui.pump_frame();
    assert_eq!(ui.row("Cyd").bounds().y0, below);
}

#[test]
fn groups_fold_and_columns_have_totals() {
    let rows = orders(4);
    let mut ui = TestApp::builder().size(400, 400).mount(|| {
        table(rows, |o: &Order| o.id)
            .columns([
                customer(),
                total().footer(|rows| rows.map(|o| o.total).sum::<u32>().to_string()),
            ])
            .group_by(|o: &Order| o.city.to_owned())
    });
    // 0 + 37 + 74 + 10.
    ui.expect_text("121");
    let drawn = ui.drawn_texts();
    assert!(drawn.contains(&"74") && drawn.contains(&"47"), "{drawn:?}");
    ui.row("Recife").click();
    ui.pump_frame();
    ui.row("Ada").expect_hidden();
    ui.row("Bob").expect_visible();
    ui.row("Recife").click();
    ui.pump_frame();
    ui.row("Ada").expect_visible();
}

#[test]
fn cell_navigation_copies_a_cell_and_rows_copy_as_a_sheet() {
    let rows = orders(3);
    let chosen = signal(HashSet::<u32>::new());
    let mut ui = TestApp::builder().size(400, 300).mount(|| {
        table(rows, |o: &Order| o.id)
            .columns([customer(), city()])
            .selected_many(chosen)
            .copy_headers()
    });
    ui.row("Ada").select();
    ui.press_key(Key::Down, Modifiers::SHIFT);
    ui.press_key(Key::Char('c'), ctrl());
    assert_eq!(
        ui.clipboard_text().as_deref(),
        Some("Customer\tCity\nAda\tRecife\nBob\tOlinda")
    );

    let mut ui = TestApp::builder().size(400, 300).mount(|| {
        table(rows, |o: &Order| o.id)
            .columns([customer(), city()])
            .cell_navigation()
            .copyable()
    });
    ui.row("Bob").cell("Bob").click();
    ui.press_key(Key::Right, Modifiers::empty());
    ui.press_key(Key::Char('c'), ctrl());
    assert_eq!(ui.clipboard_text().as_deref(), Some("Olinda"));
}

#[test]
fn enter_goes_into_a_cell_view_and_escape_comes_back() {
    let rows = orders(3);
    let pressed = signal(0);
    let selected = signal(None::<u32>);
    let mut ui = TestApp::builder().size(400, 300).mount(|| {
        table(rows, |o: &Order| o.id)
            .columns([
                customer(),
                Column::view("Act", move |_: Row<Order>| {
                    button("Go").on_click(move || pressed.update(|p| *p += 1))
                }),
            ])
            .selected(selected)
            .cell_navigation()
    });
    ui.row("Ada").cell("Ada").click();
    ui.press_key(Key::Right, Modifiers::empty());
    ui.press_key(Key::Enter, Modifiers::empty());
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(pressed.get(), 1);
    ui.press_key(Key::Escape, Modifiers::empty());
    ui.press_key(Key::Down, Modifiers::empty());
    assert_eq!(selected.get(), Some(1));
}

type Pending = Rc<RefCell<Vec<(Query, Reply<Order>)>>>;

fn server() -> (Remote<Order>, Pending) {
    let pending: Pending = Default::default();
    let asked = pending.clone();
    let source = remote(move |query, reply| asked.borrow_mut().push((query, reply))).page_size(50);
    (source, pending)
}

fn page(from: usize, count: usize) -> Vec<Order> {
    (from..from + count)
        .map(|id| Order {
            id: id as u32,
            customer: format!("C{id}"),
            total: id as u32,
            city: "Recife",
        })
        .collect()
}

fn take(pending: &Pending) -> (Query, Reply<Order>) {
    pending.borrow_mut().remove(0)
}

#[test]
fn a_remote_table_asks_for_what_shows_and_all_matching_is_its_own_state() {
    let (source, pending) = server();
    let state = table_state();
    let handle = scroll_handle();
    let selection = signal(TableSelection::<u32>::default());
    let mut ui = TestApp::builder().size(400, 300).mount(|| {
        table(source, |o: &Order| o.id)
            .columns([Column::check(), customer(), total().sortable(true)])
            .state(state)
            .selection(selection)
            .scroll_handle(handle)
    });
    ui.pump_frame();
    ui.expect_text("Loading…");
    let (query, reply) = take(&pending);
    assert_eq!((query.offset, query.limit), (0, 50));
    reply.page_of(page(0, 50), 10_000);
    ui.run_until_idle();
    ui.row("C0").expect_visible();
    assert_eq!(
        ui.by_role(Role::Grid).resolve().node.row_count(),
        Some(10_001)
    );

    let at = header(&mut ui, "Select all").center();
    ui.click_at(at);
    assert_eq!(
        selection.get(),
        TableSelection::AllMatching {
            except: HashSet::new()
        }
    );
    ui.by_role(Role::CheckBox).name("C1").click();
    assert_eq!(
        selection.get(),
        TableSelection::AllMatching {
            except: HashSet::from([1])
        }
    );

    handle.set(Point::new(0., 200_000.));
    ui.run_until_idle();
    ui.pump_frame();
    let (query, reply) = take(&pending);
    assert!(query.offset > 1_000, "asked from {}", query.offset);
    reply.page_of(page(query.offset, query.limit), 10_000);
    ui.run_until_idle();

    ui.by_role(Role::ColumnHeader).name("Total").click();
    ui.run_until_idle();
    let (query, _reply) = take(&pending);
    assert_eq!(query.sort.first().map(|s| s.column.as_str()), Some("Total"));
}

#[test]
fn a_failed_load_offers_a_retry_and_the_slots_can_be_replaced() {
    let (source, pending) = server();
    let mut ui = TestApp::builder().size(400, 300).mount(|| {
        table(source, |o: &Order| o.id)
            .columns([customer()])
            .loading(|| text("Fetching orders"))
            .empty(|| text("No orders"))
    });
    ui.pump_frame();
    ui.expect_text("Fetching orders");
    take(&pending).1.fail("Server unreachable");
    ui.run_until_idle();
    ui.expect_text("Server unreachable");
    ui.button("Retry").click();
    ui.run_until_idle();
    take(&pending).1.page_of(Vec::new(), 0);
    ui.run_until_idle();
    ui.expect_text("No orders");
}

#[test]
fn a_hundred_thousand_rows_and_fifty_columns_build_only_what_shows() {
    let rows = signal((0..100_000u32).collect::<Vec<_>>());
    let built = Rc::new(std::cell::Cell::new(0));
    let count = built.clone();
    let state = table_state();
    let handle = scroll_handle();
    let selected = signal(None);
    let mut ui = TestApp::builder().size(800, 400).mount(|| {
        table(rows, |r: &u32| *r)
            .columns((0..50).map(|column| {
                let count = count.clone();
                Column::view(format!("C{column}"), move |row: Row<u32>| {
                    count.set(count.get() + 1);
                    text(move || row.with(|r| format!("{r}.{column}")))
                })
                .sort_by(|a: &u32, b: &u32| a.cmp(b))
                .width(100)
            }))
            .state(state)
            .selected(selected)
            .scroll_handle(handle)
    });
    let first = built.get();
    assert!(first <= 14 * 9, "built {first} cells");
    assert!(ui.smoke_capture().node_count < 200);
    selected.set(Some(3));
    ui.pump_frame();
    rows.update(|all| all[50_000] = 100_001);
    ui.pump_frame();
    assert_eq!(
        built.get(),
        first,
        "a selection or far change rebuilt cells"
    );
    handle.set(Point::new(2_000., 1_000_000.));
    ui.pump_frame();
    assert!(built.get() <= 3 * first, "scrolling built {}", built.get());
    state.set_sort(vec![Sort::new("C0").descending()]);
    ui.pump_frame();
    let grid = ui.by_role(Role::Grid).resolve().node;
    assert_eq!(grid.row_count(), Some(100_001));
    assert_eq!(grid.column_count(), Some(50));
}

#[test]
fn a_title_that_is_a_signal_keeps_up() {
    let rows = orders(2);
    let title = signal("Name".to_owned());
    let mut ui = TestApp::builder().size(400, 200).mount(|| {
        table(rows, |o: &Order| o.id).columns([Column::text(title, |o: &Order| &o.customer)])
    });
    title.set("Nome".into());
    ui.pump_frame();
    ui.by_role(Role::ColumnHeader).name("Nome").expect_visible();
}

#[test]
fn an_unknown_total_asks_for_more_at_the_end() {
    let (source, pending) = server();
    let handle = scroll_handle();
    let mut ui = TestApp::builder().size(400, 300).mount(|| {
        table(source, |o: &Order| o.id)
            .columns([customer()])
            .scroll_handle(handle)
    });
    ui.pump_frame();
    take(&pending).1.page(page(0, 50), true);
    ui.run_until_idle();
    handle.scroll_to_bottom();
    ui.run_until_idle();
    ui.pump_frame();
    let (query, reply) = take(&pending);
    assert_eq!(query.offset, 50);
    reply.page(page(50, 10), false);
    ui.run_until_idle();
    handle.scroll_to_bottom();
    ui.run_until_idle();
    ui.pump_frame();
    ui.row("C59").expect_visible();
    assert!(pending.borrow().is_empty(), "asked past the end");
}

#[test]
fn a_height_that_changes_above_does_not_move_what_is_read() {
    let rows = orders(100);
    let tall = signal(false);
    let handle = scroll_handle();
    let mut ui = TestApp::builder().size(400, 200).mount(|| {
        table(rows, |o: &Order| o.id)
            .columns([customer()])
            .row_heights(move |o: &Order| if o.id == 3 && tall.get() { 90. } else { 30. })
            .scroll_handle(handle)
    });
    handle.set(Point::new(0., 900.));
    ui.pump_frame();
    let before = ui.row("Customer 31").bounds().y0;
    tall.set(true);
    ui.pump_frame();
    assert_eq!(ui.row("Customer 31").bounds().y0, before);
}

#[test]
fn the_position_survives_the_view_being_built_again() {
    let rows = orders(200);
    let handle = scroll_handle();
    let shown = signal(true);
    let mut ui = TestApp::builder().size(400, 200).mount(|| {
        sagui::widgets::dynamic::when(shown, move || {
            table(rows, |o: &Order| o.id)
                .columns([customer()])
                .scroll_handle(handle)
                .height(180)
        })
    });
    handle.set(Point::new(0., 1_000.));
    ui.pump_frame();
    shown.set(false);
    ui.pump_frame();
    shown.set(true);
    ui.pump_frame();
    assert_eq!(handle.offset().y, 1_000.);
}

#[test]
fn a_mounted_view_belongs_to_its_cell_for_accessibility() {
    let rows = orders(2);
    let mut ui = TestApp::builder().size(400, 200).mount(|| {
        table(rows, |o: &Order| o.id)
            .columns([
                customer(),
                Column::view("Act", |_: Row<Order>| button("Go")),
            ])
            .accessible_label("Orders")
    });
    let tree = ui.semantics();
    let go = tree.iter().find(|n| n.name() == "Go").expect("a button");
    let cell = tree.iter().find(|n| n.id == go.parent).expect("a parent");
    assert_eq!(cell.node.role(), Role::GridCell);
    ui.row("Ada").button("Go").expect_visible();
    ui.assert_accessible();
}

#[test]
fn the_last_row_can_be_read_above_the_horizontal_scrollbar() {
    let rows = orders(40);
    let handle = scroll_handle();
    let mut ui = TestApp::builder().size(300, 200).mount(|| {
        table(rows, |o: &Order| o.id)
            .columns([customer().width(250), city().width(250)])
            .scroll_handle(handle)
    });
    let grid = ui.by_role(Role::Grid).bounds();
    handle.scroll_to_bottom();
    ui.pump_frame();
    ui.pump_frame();
    let last = ui.row("Customer 39").bounds();
    // The bar takes 12 DIP at the bottom of the frame.
    assert!(last.y1 <= grid.y1 - 12., "{last:?} in {grid:?}");
}

#[test]
fn the_horizontal_scrollbar_takes_its_own_strip_of_the_body() {
    use sagui::core::render::RenderCommand;
    let rows = orders(40);
    let mut ui = TestApp::builder().size(300, 200).mount(|| {
        table(rows, |o: &Order| o.id).columns([customer().width(250), city().width(250)])
    });
    let grid = ui.by_role(Role::Grid).bounds();
    let mut clips: Vec<Rect> = Vec::new();
    let mut rows_drawn = 0;
    for command in ui.commands() {
        match command {
            RenderCommand::PushClip(rect) => clips.push(*rect),
            RenderCommand::PopClip => {
                clips.pop();
            }
            RenderCommand::DrawText { text, .. }
                if ["Ada", "Bob", "Cyd", "Dee", "Eve", "Fay"].contains(&text.as_str()) =>
            {
                rows_drawn += 1;
                let bottom = clips.iter().fold(f64::MAX, |y, clip| y.min(clip.y1));
                assert!(
                    bottom <= grid.y1 - 12.,
                    "{text} under the bar: {bottom} in {grid:?}"
                );
            }
            _ => {}
        }
    }
    assert!(rows_drawn > 1);
}

#[test]
fn a_column_as_wide_as_its_content_measures_header_and_rows() {
    let rows = orders(3);
    let mut ui = TestApp::builder()
        .size(600, 200)
        .mount(|| table(rows, |o: &Order| o.id).columns([customer().auto_width(), city()]));
    let narrow = header(&mut ui, "Customer").width();
    assert!(narrow < 150., "{narrow}");
    // Measured once: new data does not make the columns jump.
    rows.update(|all| all[0].customer = "A much longer name than before".into());
    ui.pump_frame();
    assert_eq!(header(&mut ui, "Customer").width(), narrow);
}

#[test]
fn a_failed_load_can_have_its_own_view_and_keeps_the_rows_it_has() {
    let (source, pending) = server();
    let handle = scroll_handle();
    let mut ui = TestApp::builder().size(400, 400).mount(|| {
        table(source, |o: &Order| o.id)
            .columns([customer(), total().footer(|rows| rows.count().to_string())])
            .scroll_handle(handle)
            .failed(|message, retry| button(format!("Again: {message}")).on_click(move || retry()))
    });
    ui.pump_frame();
    // No totals of nothing.
    ui.by_role(Role::Label).expect_count(0);
    take(&pending).1.fail("offline");
    ui.run_until_idle();
    ui.button("Again: offline").click();
    ui.run_until_idle();
    take(&pending).1.page(page(0, 50), true);
    ui.run_until_idle();
    handle.scroll_to_bottom();
    ui.run_until_idle();
    ui.pump_frame();
    take(&pending).1.fail("later");
    ui.run_until_idle();
    handle.scroll_to_bottom();
    ui.pump_frame();
    let button = ui.button("Again: later").bounds();
    let last = ui.row("C49").bounds();
    assert!(button.y0 >= last.y1, "{button:?} covers {last:?}");
    ui.button("Again: later").click();
    ui.run_until_idle();
    assert_eq!(pending.borrow().len(), 1);
}

#[test]
fn a_finger_scrolls_both_ways_and_drags_a_divider() {
    let rows = orders(60);
    let handle = scroll_handle();
    let state = table_state();
    let mut ui = TestApp::builder().size(300, 300).mount(|| {
        table(rows, |o: &Order| o.id)
            .columns([customer().width(200), city().width(200)])
            .state(state)
            .scroll_handle(handle)
    });
    let swipe = |ui: &mut TestApp, from: Point, to: Point| {
        ui.touch(TouchPhase::Started, 1, from);
        for step in 1..=8 {
            let at = from.lerp(to, f64::from(step) / 8.);
            ui.advance_time(std::time::Duration::from_millis(16));
            ui.touch(TouchPhase::Moved, 1, at);
        }
        ui.advance_time(std::time::Duration::from_millis(200));
        ui.touch(TouchPhase::Ended, 1, to);
        ui.run_until_idle();
    };
    swipe(&mut ui, Point::new(150., 250.), Point::new(150., 100.));
    assert!(handle.offset().y > 50., "{:?}", handle.offset());
    swipe(&mut ui, Point::new(250., 150.), Point::new(100., 150.));
    assert!(handle.offset().x > 50., "{:?}", handle.offset());
    handle.set(Point::ZERO);
    ui.pump_frame();
    let edge = header(&mut ui, "Customer");
    let grip = Point::new(edge.x1, edge.center().y);
    swipe(&mut ui, grip, Point::new(grip.x - 60., grip.y));
    assert_eq!(state.width("Customer"), Some(140.));
}

type Stock = (RwSignal<bool>, RwSignal<i32>);

fn stock() -> (Stock, TestApp) {
    let (paid, total) = (signal(false), signal(10i32));
    let ui = TestApp::builder().size(500, 300).mount(|| {
        table(signal(vec![7u32]), |i| *i).columns([
            Column::computed("Item", |i: &u32| format!("Item {i}")),
            Column::computed("Paid", move |_: &u32| paid.get().to_string()).editor(move |_| {
                let value = signal(paid.get());
                CellEditor::new(checkbox("Paid", value)).on_commit(move || paid.set(value.get()))
            }),
            Column::number("Total", move |_: &u32| total.get()).editor(move |_| {
                let value = signal(total.get());
                CellEditor::new(number_input(value).accessible_label("Amount"))
                    .on_commit(move || total.set(value.get()))
            }),
        ])
    });
    ((paid, total), ui)
}

#[test]
fn a_checkbox_edits_a_cell() {
    let ((paid, _), mut ui) = stock();
    ui.row("Item 7").cell("false").double_click();
    ui.by_role(Role::CheckBox).name("Paid").expect_focused();
    ui.press_key(Key::Space, Modifiers::empty());
    // Enter is the check box's own key, so Tab accepts and goes on.
    ui.press_key(Key::Tab, Modifiers::empty());
    assert!(paid.get());
    ui.by_role(Role::CheckBox).name("Paid").expect_count(0);
    ui.press_key(Key::Escape, Modifiers::empty());
    ui.row("Item 7").cell("true").expect_visible();
}

#[test]
fn a_number_input_edits_a_cell() {
    let ((_, total), mut ui) = stock();
    ui.row("Item 7").cell("10").double_click();
    ui.press_key(Key::Char('a'), ctrl());
    ui.type_text("25");
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(total.get(), 25);
    ui.row("Item 7").cell("25").expect_visible();
}

#[test]
fn a_view_in_a_list_row_belongs_to_its_option() {
    let rows = orders(2);
    let ui = TestApp::builder().size(400, 200).mount(|| {
        list(rows, |o: &Order| o.id)
            .label(|o| &o.customer)
            .item(|_| button("Go"))
    });
    let tree = ui.semantics();
    let go = tree.iter().find(|n| n.name() == "Go").expect("a button");
    let option = tree.iter().find(|n| n.id == go.parent).expect("a parent");
    assert_eq!(option.node.role(), Role::ListBoxOption);
}

#[test]
fn a_vec_of_selected_rows_keeps_the_order_of_choice() {
    let chosen = signal(vec![3u32]);
    let mut ui = TestApp::builder().size(400, 300).mount(|| {
        table(orders(5), |o: &Order| o.id)
            .columns([Column::check(), customer()])
            .selected_many(chosen)
    });
    for name in ["Cyd", "Ada"] {
        let at = ui.by_role(Role::CheckBox).name(name).bounds().center();
        ui.click_at(at);
    }
    assert_eq!(chosen.get(), [3, 2, 0]);
    ui.by_role(Role::ColumnHeader)
        .name("Select all")
        .expect_mixed();
}

type Cities = (RwSignal<Option<&'static str>>, TestApp);

fn city_editor() -> Cities {
    let saved = signal(Some("Recife"));
    let ui = TestApp::builder().size(500, 400).mount(|| {
        table(signal(vec![7u32]), |i| *i).columns([
            Column::computed("Item", |i: &u32| format!("Item {i}")),
            Column::computed("City", move |_: &u32| saved.get().unwrap_or("").to_owned()).editor(
                move |_| {
                    let value = signal(saved.get());
                    let cities = signal(vec!["Recife", "Olinda", "Natal"]);
                    CellEditor::new(select_of(cities).selected(value))
                        .on_commit(move || saved.set(value.get()))
                },
            ),
        ])
    });
    (saved, ui)
}

#[test]
fn a_select_edits_a_cell_and_its_list_does_not_end_the_edit() {
    let (saved, mut ui) = city_editor();
    ui.row("Item 7").cell("Recife").double_click();
    ui.pump_frame();
    ui.by_role(Role::ComboBox).expect_focused();
    ui.press_key(Key::Down, Modifiers::empty());
    ui.by_role(Role::ListBoxOption).name("Natal").click();
    ui.pump_frame();
    // Choosing with the pointer leaves the cell in edit.
    ui.by_role(Role::ComboBox).expect_value("Natal");
    assert_eq!(saved.get(), Some("Recife"));
    ui.press_key(Key::Tab, Modifiers::empty());
    assert_eq!(saved.get(), Some("Natal"));
    ui.by_role(Role::ComboBox).expect_count(0);
}

#[test]
fn escape_closes_the_list_of_a_cell_editor_before_the_edit() {
    let (saved, mut ui) = city_editor();
    ui.row("Item 7").cell("Recife").double_click();
    ui.pump_frame();
    ui.press_key(Key::Down, Modifiers::empty());
    ui.press_key(Key::Down, Modifiers::empty());
    ui.press_key(Key::Enter, Modifiers::empty());
    ui.pump_frame();
    // Enter chose in the list, and the edit goes on.
    ui.by_role(Role::ListBoxOption).expect_count(0);
    ui.by_role(Role::ComboBox).expect_value("Olinda");
    ui.press_key(Key::Down, Modifiers::empty());
    ui.press_key(Key::Escape, Modifiers::empty());
    ui.by_role(Role::ListBoxOption).expect_count(0);
    ui.by_role(Role::ComboBox).expect_value("Olinda");
    ui.press_key(Key::Escape, Modifiers::empty());
    ui.by_role(Role::ComboBox).expect_count(0);
    assert_eq!(saved.get(), Some("Recife"));
}

#[cfg(feature = "locale-en")]
#[derive(Clone)]
struct Delivery {
    id: u32,
    due: Option<SimpleDate>,
}

#[cfg(feature = "locale-en")]
fn deliveries() -> RwSignal<Vec<Delivery>> {
    let due = [
        Some(SimpleDate::new(2027, 1, 5)),
        None,
        Some(SimpleDate::new(2026, 12, 24)),
    ];
    signal(
        due.into_iter()
            .zip(0..)
            .map(|(due, id)| Delivery { id, due })
            .collect(),
    )
}

#[cfg(feature = "locale-en")]
fn due_texts(ui: &TestApp) -> Vec<String> {
    let mut runs: Vec<_> = ui
        .text_runs()
        .into_iter()
        .filter(|run| run.text.contains('/'))
        .collect();
    runs.sort_by(|a, b| a.bounds.y0.total_cmp(&b.bounds.y0));
    runs.into_iter().map(|run| run.text).collect()
}

#[cfg(feature = "locale-en")]
#[test]
fn a_date_column_follows_the_language_and_sorts_by_the_calendar() {
    let locale = |day_first: bool| {
        let english = sagui::core::localization::packs::english();
        let mut formats = english.formats().clone();
        if day_first {
            formats.date_order = sagui::core::localization::DateOrder::DayMonthYear;
        }
        english.with_formats(formats)
    };
    let mount = |day_first: bool| {
        TestApp::builder()
            .size(400, 300)
            .locale(locale(day_first))
            .mount(|| {
                table(deliveries(), |d: &Delivery| d.id).columns([
                    Column::date("Due", |d: &Delivery| d.due),
                    Column::date("Sent", |_: &Delivery| SimpleDate::new(2000, 2, 3))
                        .format_date(|d| format!("y{}", d.year)),
                ])
            })
    };
    assert_eq!(due_texts(&mount(false)), ["01/05/2027", "12/24/2026"]);
    let mut ui = mount(true);
    assert_eq!(due_texts(&ui), ["05/01/2027", "24/12/2026"]);
    let sent = ui
        .text_runs()
        .into_iter()
        .filter(|run| run.text == "y2000")
        .count();
    assert_eq!(sent, 3, "format_date writes them");
    // As text, "05/01" would come before "24/12".
    ui.by_role(Role::ColumnHeader).name("Due").click();
    assert_eq!(due_texts(&ui), ["24/12/2026", "05/01/2027"]);
    ui.by_role(Role::ColumnHeader).name("Due").click();
    assert_eq!(due_texts(&ui), ["05/01/2027", "24/12/2026"]);
}

fn delivery_editor() -> (RwSignal<SimpleDate>, TestApp) {
    let saved = signal(SimpleDate::new(2026, 12, 24));
    let ui = TestApp::builder()
        .size(700, 600)
        .today(2026, 12, 24)
        .mount(|| {
            table(signal(vec![7u32]), |i| *i).columns([
                Column::computed("Item", |i: &u32| format!("Item {i}")),
                Column::date("Due", move |_: &u32| saved.get()).editor(move |_| {
                    let value = signal(saved.get());
                    CellEditor::new(date_picker(value)).on_commit(move || saved.set(value.get()))
                }),
            ])
        });
    (saved, ui)
}

#[test]
fn a_date_picker_edits_a_cell_and_its_calendar_does_not_end_the_edit() {
    let (saved, mut ui) = delivery_editor();
    ui.row("Item 7").cell("12/24/2026").double_click();
    ui.pump_frame();
    ui.press_key(Key::F(4), Modifiers::empty());
    ui.pump_frame();
    assert!(ui.has_open_popups());
    // Right, then Enter, chooses the next day in the calendar.
    ui.press_key(Key::Right, Modifiers::empty());
    ui.press_key(Key::Enter, Modifiers::empty());
    ui.pump_frame();
    assert!(!ui.has_open_popups());
    assert_eq!(saved.get(), SimpleDate::new(2026, 12, 24), "still editing");
    ui.press_key(Key::F(4), Modifiers::empty());
    ui.pump_frame();
    ui.press_key(Key::Escape, Modifiers::empty());
    ui.pump_frame();
    assert!(!ui.has_open_popups(), "Escape closes the calendar first");
    ui.press_key(Key::Tab, Modifiers::empty());
    assert_eq!(saved.get(), SimpleDate::new(2026, 12, 25));
}

#[test]
fn enter_commits_a_date_and_a_click_on_a_day_does_not() {
    let (saved, mut ui) = delivery_editor();
    ui.row("Item 7").cell("12/24/2026").double_click();
    ui.pump_frame();
    ui.press_key(Key::F(4), Modifiers::empty());
    ui.pump_frame();
    ui.by_role(Role::GridCell)
        .name("Tuesday, 29 December 2026")
        .click();
    ui.pump_frame();
    assert_eq!(saved.get(), SimpleDate::new(2026, 12, 24), "still editing");
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(saved.get(), SimpleDate::new(2026, 12, 29));
    ui.row("Item 7").cell("12/29/2026").expect_visible();
}

#[test]
fn a_column_that_does_not_move_is_a_wall_for_the_others() {
    let state = table_state();
    let mut ui = TestApp::builder().size(600, 300).mount(|| {
        table(orders(3), |o: &Order| o.id)
            .columns([customer(), total().movable(false), city()])
            .state(state)
            .configurable_columns()
    });
    // Dragging City across Total leaves it where it was.
    let from = header(&mut ui, "City").center();
    let to = header(&mut ui, "Customer");
    ui.drag(from, Point::new(to.x0 + 10., from.y));
    let shown = |ui: &mut TestApp| {
        let mut names = ["Customer", "Total", "City"];
        names.sort_by(|a, b| header(ui, a).x0.total_cmp(&header(ui, b).x0));
        names
    };
    assert_eq!(shown(&mut ui), ["Customer", "Total", "City"]);
    // Neither does the fixed column itself move.
    let from = header(&mut ui, "Total").center();
    let to = header(&mut ui, "City");
    ui.drag(from, Point::new(to.x1 - 10., from.y));
    assert_eq!(shown(&mut ui), ["Customer", "Total", "City"]);
    // Keys obey the same rule.
    ui.row("Ada").select();
    ui.press_key(Key::Up, Modifiers::empty());
    ui.press_key(Key::Right, ctrl());
    ui.pump_frame();
    assert_eq!(shown(&mut ui), ["Customer", "Total", "City"]);
}

#[test]
fn a_column_that_is_not_resizable_keeps_its_width() {
    let state = table_state();
    let mut ui = TestApp::builder().size(600, 300).mount(|| {
        table(orders(3), |o: &Order| o.id)
            .columns([customer().width(200).resizable(false), city()])
            .state(state)
    });
    let edge = header(&mut ui, "Customer");
    let grip = Point::new(edge.x1, edge.center().y);
    ui.drag(grip, Point::new(grip.x + 60., grip.y));
    ui.double_click_at(grip);
    ui.row("Ada").select();
    ui.press_key(Key::Up, Modifiers::empty());
    ui.press_key(Key::Right, Modifiers::SHIFT);
    ui.pump_frame();
    assert_eq!(state.width("Customer"), None);
    assert_eq!(header(&mut ui, "Customer").width(), edge.width());
}

#[test]
fn a_column_that_is_not_sortable_ignores_a_header_click() {
    let state = table_state();
    let mut ui = TestApp::builder().size(600, 300).mount(|| {
        table(orders(3), |o: &Order| o.id)
            .columns([customer().sortable(false), city()])
            .state(state)
    });
    ui.by_role(Role::ColumnHeader).name("Customer").click();
    assert!(state.sort().is_empty());
}

#[test]
fn a_custom_cell_draws_its_text_level_with_a_plain_one() {
    use sagui::core::render::RenderCommand;
    let rows = signal(vec![1u32]);
    let mut ui = TestApp::builder().size(400., 200.).mount(move || {
        table(rows, |r| *r).columns([
            Column::computed("A", |_: &u32| "plain".to_owned()),
            Column::view("B", |_: Row<u32>| text("viewed")),
            Column::view("C", |_: Row<u32>| label("labelled")),
        ])
    });
    ui.run_until_idle();
    let baseline = |wanted: &str| {
        ui.commands()
            .iter()
            .find_map(|c| match c {
                RenderCommand::DrawText { text, origin, .. } if text == wanted => Some(origin.y),
                _ => None,
            })
            .unwrap()
    };
    let (plain, viewed) = (baseline("plain"), baseline("viewed"));
    assert!(
        (plain - viewed).abs() < 0.01,
        "plain text at {plain}, the view's at {viewed}"
    );
}
