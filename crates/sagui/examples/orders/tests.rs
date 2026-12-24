use crate::data::{Db, Server, Status};
use crate::layout::Store;
use sagui::core::event::{Key, Modifiers};
use sagui::headless::{Role, TestApp};
use sagui::prelude::*;

const TODAY: SimpleDate = SimpleDate::new(2026, 12, 24);

struct Run {
    ui: TestApp,
    server: Server,
}

fn run(width: u32, height: u32, store: Store) -> Run {
    let server = Server::held(Db::seeded(TODAY));
    let handle = server.clone();
    let mut prefs = None;
    let ui = TestApp::builder()
        .size(width, height)
        .today(TODAY.year, TODAY.month, TODAY.day)
        .pixels()
        .mount(|| {
            let made = store.prefs();
            prefs = Some(made);
            crate::app(handle, &store, made)
        });
    let prefs = prefs.expect("mounted");
    let ui = ui
        .bind_theme(move || prefs.theme())
        .theme_mode(prefs.appearance);
    Run { ui, server }
}

impl Run {
    /// Lets the server answer everything, in order, and delivers the answers.
    fn settle(&mut self) {
        // Long enough for a debounced search. Not `run_until_idle`, which never
        // returns while a spinner waits for an answer.
        self.ui.advance_time(std::time::Duration::from_millis(400));
        while self.server.waiting() > 0 {
            self.server.answer(0);
            self.ui.run_tasks();
            self.ui.advance_time(std::time::Duration::from_millis(400));
        }
    }

    fn shot(&self, name: &str) {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/review");
        std::fs::create_dir_all(dir).unwrap();
        self.ui.save_png(format!("{dir}/{name}.png")).unwrap();
    }
}

fn started() -> Run {
    let mut run = run(1400, 900, Store::default());
    run.settle();
    run
}

#[test]
fn screenshots() {
    let mut r = started();
    r.shot("orders-1400");
    r.ui.button("#1136").click();
    r.settle();
    r.shot("orders-1400-details");
}

#[test]
fn search_and_filters_send_one_request_each_and_ignore_stale_answers() {
    let mut r = started();
    assert_eq!(r.server.waiting(), 0);
    r.ui.expect_text("137 orders");

    // Typing sends nothing until it pauses, and then one request.
    r.ui.input("Search").fill("standing");
    assert_eq!(r.server.waiting(), 0);
    r.ui.run_until_idle();
    assert_eq!(r.server.waiting(), 1);
    r.settle();
    let standing = r
        .server
        .db()
        .orders
        .iter()
        .filter(|o| o.product == "Standing desk")
        .count();
    r.ui.expect_text(&format!("{standing} orders"));

    // Two changes of filter, answered newest first: the old answer is ignored.
    r.ui.select("Status").choose("Paid");
    r.ui.press_key(Key::Escape, Modifiers::empty());
    assert_eq!(r.server.waiting(), 1);
    r.ui.select("Status").choose("Pending");
    r.ui.press_key(Key::Escape, Modifiers::empty());
    assert_eq!(r.server.waiting(), 2);
    r.server.answer(1);
    r.ui.run_tasks();
    let count = r
        .server
        .db()
        .orders
        .iter()
        .filter(|o| o.product == "Standing desk")
        .filter(|o| matches!(o.status, Status::Paid | Status::Pending))
        .count();
    r.ui.expect_text(&format!("{count} orders"));
    r.server.answer(0);
    r.ui.run_tasks();
    r.ui.run_until_idle();
    r.ui.expect_text(&format!("{count} orders"));
}

#[test]
fn a_failed_load_can_be_retried() {
    let mut r = run(1400, 900, Store::default());
    r.ui.run_until_idle();
    r.server.fail(0);
    r.ui.run_tasks();
    r.ui.run_until_idle();
    r.ui.expect_text("Could not load orders");
    r.shot("orders-failed");
    r.ui.button("Try again").click();
    assert_eq!(r.server.waiting(), 1);
    r.settle();
    r.ui.expect_text("137 orders");
}

#[test]
fn create_validate_edit_and_delete() {
    let mut r = started();
    r.ui.button("New order").click();
    // The form asks for the customers as it opens.
    r.settle();
    r.ui.dialog("New order").button("Create order").click();
    r.shot("orders-form-errors");
    assert_eq!(r.server.waiting(), 0, "an invalid form is not sent");
    r.ui.by_text("This field is required").expect_count(3);

    r.ui.select("Customer").search("acme");
    r.settle();
    r.ui.select("Customer").choose("Acme Studio");
    r.ui.input("Product").fill("Desk lamp");
    r.ui.input("Unit price").fill("12.50");
    r.shot("orders-form");
    r.ui.button("Create order").click();
    r.ui.button("Create order").expect_disabled();
    r.settle();
    r.ui.expect_text("Order #1137 created");
    r.ui.expect_text("138 orders");
    {
        let db = r.server.db();
        let order = db.orders.iter().find(|o| o.id == 1137).expect("saved");
        assert_eq!(
            (order.customer_name.as_str(), order.price, order.date),
            ("Acme Studio", 12.5, TODAY)
        );
    }
    r.shot("orders-created");

    r.ui.button("#1137").click();
    r.settle();
    r.ui.button("Edit").click();
    r.ui.input("Quantity").fill("3");
    r.ui.button("Save changes").click();
    r.settle();
    r.ui.expect_text("Order #1137 saved");
    r.ui.expect_text("3 × $ 12.50");

    r.ui.button("Delete").click();
    r.ui.dialog("Delete order?").button("Cancel").click();
    assert_eq!(r.server.db().orders.len(), 138);
    r.ui.button("Delete").click();
    r.shot("orders-confirm");
    r.ui.dialog("Delete order?").button("Delete").click();
    r.settle();
    r.ui.expect_text("1 order deleted");
    r.ui.expect_text("137 orders");
}

#[test]
fn a_failed_save_keeps_the_form() {
    let mut r = started();
    r.ui.button("#1136").click();
    r.settle();
    r.ui.button("Edit").click();
    r.settle();
    r.ui.input("Product").fill("Desk lamp");
    r.ui.button("Save changes").click();
    r.server.fail(0);
    r.ui.run_tasks();
    r.ui.run_until_idle();
    r.ui.expect_text("The server did not answer. Check your connection.");
    r.shot("orders-save-failed");
    r.ui.button("Save changes").expect_enabled();
}

#[test]
fn deleting_everything_that_matches_reaches_rows_not_loaded() {
    let mut r = started();
    r.ui.select("Status").choose("Cancelled");
    r.ui.press_key(Key::Escape, Modifiers::empty());
    r.settle();
    let cancelled = |r: &Run| {
        let db = r.server.db();
        db.orders
            .iter()
            .filter(|o| o.status == Status::Cancelled)
            .count()
    };
    let count = cancelled(&r);
    assert!(count > 0 && count < 137);
    r.ui.by_text("Select all").click();
    r.shot("orders-selected");
    r.ui.button("Delete selected").click();
    r.ui.dialog("Delete orders?").button("Delete").click();
    r.settle();
    assert_eq!(cancelled(&r), 0);
    assert_eq!(r.server.db().orders.len(), 137 - count);
}

#[test]
fn the_narrow_layout_opens_details_in_a_dialog() {
    let mut r = run(420, 760, Store::default());
    r.settle();
    r.shot("orders-420");
    r.ui.button("Toggle navigation").click();
    r.ui.advance_time(std::time::Duration::from_millis(400));
    r.shot("orders-420-pane");
    r.ui.press_key(Key::Escape, Modifiers::empty());
    r.ui.expect_no_overflow();
    r.ui.button("#1136").click();
    r.settle();
    r.ui.dialog("Order #1136").expect_visible();
    r.shot("orders-420-details");
    r.ui.button("Close").click();
    r.ui.dialog("Order #1136").expect_count(0);
}

#[test]
fn the_layout_is_saved_and_restored() {
    let path = std::env::temp_dir().join(format!("sagui-orders-test-{}.txt", std::process::id()));
    let _ = std::fs::remove_file(&path);

    let mut r = run(1400, 900, Store::open(path.clone()));
    r.settle();
    // Newest first without a saved layout; a click on a header sorts by it.
    r.ui.by_role(Role::ColumnHeader).name("Total").click();
    r.settle();
    // Widen Product by its divider, then drag it in front of Customer.
    let product = r.ui.by_role(Role::ColumnHeader).name("Product").bounds();
    let edge = Point::new(product.x1, product.center().y);
    r.ui.drag(edge, Point::new(edge.x + 60.0, edge.y));
    let product = r.ui.by_role(Role::ColumnHeader).name("Product").bounds();
    let customer = r.ui.by_role(Role::ColumnHeader).name("Customer").bounds();
    r.ui.drag(
        product.center(),
        Point::new(customer.x0 + 10.0, customer.center().y),
    );
    r.settle();
    r.ui.by_text("Settings").click();
    r.shot("settings");
    r.ui.by_text("Dark").click();
    r.ui.by_text("Compact").click();
    r.shot("settings-dark-compact");
    let saved = std::fs::read_to_string(&path).expect("saved");
    drop(r);

    let mut again = run(1400, 900, Store::open(path.clone()));
    again.settle();
    again.shot("orders-restored-dark-compact");
    let _ = std::fs::remove_file(&path);
    assert!(saved.contains("sort=total:asc"), "{saved}");
    assert!(saved.contains("appearance=Dark"), "{saved}");
    assert!(saved.contains("spacing=Compact"), "{saved}");
    assert!(saved.contains("widths=product:"), "{saved}");
    assert!(
        saved.contains("order=check,number,date,product,customer"),
        "{saved}"
    );
    let product = again
        .ui
        .by_role(Role::ColumnHeader)
        .name("Product")
        .bounds();
    again
        .ui
        .by_role(Role::ColumnHeader)
        .name("Customer")
        .expect_right_of(product);
    again
        .ui
        .by_role(Role::ColumnHeader)
        .name("Total")
        .expect_visible();
}

#[test]
fn keyboard_only_creating_an_order() {
    let mut r = started();
    let press = |r: &mut Run, key| {
        r.ui.press_key(key, Modifiers::empty());
        r.ui.run_tasks();
    };
    // Ctrl+K, "new", Enter.
    r.ui.press_key(Key::Char('k'), Modifiers::CTRL);
    r.ui.type_text("new ord");
    press(&mut r, Key::Enter);
    r.settle();
    r.ui.dialog("New order").expect_visible();

    // Customer: typing opens and searches, Enter chooses.
    r.ui.type_text("fable");
    r.settle();
    press(&mut r, Key::Enter);
    press(&mut r, Key::Tab);
    // Product: Down takes the suggestion.
    r.ui.type_text("Lapt");
    press(&mut r, Key::Down);
    press(&mut r, Key::Enter);
    press(&mut r, Key::Tab);
    // Quantity, price.
    r.ui.press_key(Key::Char('a'), Modifiers::CTRL);
    r.ui.type_text("2");
    press(&mut r, Key::Tab);
    r.ui.type_text("40");
    press(&mut r, Key::Tab);
    r.shot("orders-form-keyboard");
    // Enter in the form submits it.
    r.ui.press_key(Key::Tab, Modifiers::SHIFT);
    press(&mut r, Key::Enter);
    r.settle();
    r.ui.expect_text("Order #1137 created");
    let db = r.server.db();
    let order = db.orders.iter().find(|o| o.id == 1137).expect("saved");
    assert_eq!(
        (
            order.customer_name.as_str(),
            order.product.as_str(),
            order.quantity,
            order.price
        ),
        ("Fable Books", "Laptop stand", 2, 40.0),
    );
}

#[test]
fn other_window_sizes_and_dark() {
    let mut r = run(900, 600, Store::default());
    r.settle();
    r.shot("orders-900");
    r.ui.button("Toggle navigation").click();
    r.ui.advance_time(std::time::Duration::from_millis(400));
    r.shot("orders-900-pane");
    r.ui.press_key(Key::Escape, Modifiers::empty());
    r.ui.button("#1136").click();
    r.settle();
    r.shot("orders-900-details");
    r.ui.button("Close").click();
    // The palette also switches the theme.
    r.ui.press_key(Key::Char('k'), Modifiers::CTRL);
    r.ui.type_text("dark");
    r.ui.press_key(Key::Enter, Modifiers::empty());
    r.settle();
    r.shot("orders-900-dark");
    r.ui.button("#1135").click();
    r.settle();
    r.shot("orders-900-details-dark");
    r.ui.button("Edit").click();
    r.settle();
    r.shot("orders-900-form-dark");
    r.ui.press_key(Key::Escape, Modifiers::empty());
    r.ui.press_key(Key::Escape, Modifiers::empty());
    r.ui.press_key(Key::Char('k'), Modifiers::CTRL);
    r.settle();
    r.shot("orders-900-palette-dark");
}

#[test]
fn the_system_appearance_is_followed_live_unless_one_is_chosen() {
    let mut r = started();
    r.ui.set_system_dark(true);
    assert!(r.ui.theme().dark);
    r.ui.by_text("Settings").click();
    r.ui.by_text("Light").click();
    assert!(!r.ui.theme().dark);
    r.ui.by_text("System").click();
    assert!(r.ui.theme().dark);
    r.ui.set_system_dark(false);
    assert!(!r.ui.theme().dark);
}
