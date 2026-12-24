//! Keyed data controls and the semantic locators that drive them.
use super::*;
use sagui_core::{
    accesskit::Role,
    localization::{Message, packs},
    reactive::signal,
};
use sagui_widgets::*;
use std::{
    cell::Cell,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
};

const LONG: &str = "A very long customer name that cannot possibly fit in its column";

fn message(f: impl FnOnce()) -> String {
    let payload = catch_unwind(AssertUnwindSafe(f)).expect_err("expected a failure");
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
        .unwrap()
}

fn drawn_at(ui: &TestHarness, wanted: &str) -> Point {
    ui.commands()
        .iter()
        .find_map(|command| match command {
            RenderCommand::DrawText { text, origin, .. } if text == wanted => Some(*origin),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{wanted:?} was not drawn: {:?}", ui.drawn_texts()))
}

#[test]
fn empty_select_opens_a_disabled_no_items_row() {
    let items = signal(Vec::<u32>::new());
    let selected = signal(None::<u32>);
    let locale = packs::english().with_override(Message::NoItems, "Nada");
    let mut ui = TestApp::builder().locale(locale).mount(|| {
        select(items, |n| *n)
            .format_label(u32::to_string)
            .accessible_label("Number")
            .selected(selected)
    });
    ui.by_role(Role::ComboBox).click();
    assert!(ui.has_open_popups());
    assert!(ui.drawn_texts().contains(&"Nada"));
    let mut row = ui.by_role(Role::Status);
    row.expect_disabled();
    assert_eq!(row.resolve().name(), "Nada");
    ui.by_role(Role::ListBoxOption).expect_count(0);

    let at = ui.by_text("Nada").bounds().center();
    ui.click_at(at);
    assert!(ui.has_open_popups(), "the row is not a choice");
    for key in [Key::Down, Key::Enter, Key::Space] {
        ui.press_key(key, Modifiers::empty());
    }
    assert_eq!(selected.get(), None);
    ui.press_key(Key::Escape, Modifiers::empty());
    assert!(!ui.has_open_popups());
}

#[test]
fn open_select_follows_its_items() {
    let items = signal(Vec::<u32>::new());
    let mut ui = TestHarness::new(select(items, |n| *n).format_label(u32::to_string));
    ui.by_role(Role::ComboBox).click();
    ui.by_text("No items").expect_visible();
    items.set(vec![7]);
    ui.pump_frame();
    ui.by_role(Role::Status).expect_count(0);
    ui.option("7").expect_visible();
}

#[test]
fn long_table_text_and_headers_end_in_an_ellipsis() {
    let rows = signal(vec![(1u32, LONG.to_owned())]);
    let mut ui = TestApp::builder().size(240, 200).mount(|| {
        table(rows, |row| row.0).columns([
            Column::text(
                "A header that is much too long for its column",
                |row: &(u32, String)| row.1.as_str(),
            ),
            Column::computed("Id", |row: &(u32, String)| row.0.to_string()).width(60),
        ])
    });
    let drawn = ui.drawn_texts();
    assert!(!drawn.contains(&LONG), "{drawn:?}");
    assert!(
        drawn
            .iter()
            .any(|t| t.starts_with("A very") && t.ends_with("...")),
        "{drawn:?}"
    );
    assert!(
        drawn
            .iter()
            .any(|t| t.starts_with("A header") && t.ends_with("...")),
        "{drawn:?}"
    );
    assert!(drawn.contains(&"Id") && drawn.contains(&"1"), "{drawn:?}");
    ui.cell(LONG).expect_visible();
    ui.by_text(LONG).expect_visible();
}

#[test]
fn long_list_text_is_shortened_and_follows_the_data_and_width() {
    let rows = signal(vec![LONG.to_owned()]);
    let mut ui = TestApp::builder()
        .size(200, 200)
        .mount(|| list(rows, |row| row.clone()).format_label(String::clone));
    let shortened = |ui: &TestHarness| {
        ui.drawn_texts()
            .into_iter()
            .find(|t| t.ends_with("..."))
            .map(str::to_owned)
    };
    let narrow = shortened(&ui).expect("shortened");
    ui.resize(300, 200);
    assert!(shortened(&ui).expect("still long").len() > narrow.len());
    ui.resize(900, 200);
    assert!(ui.drawn_texts().contains(&LONG));
    rows.set(vec!["short".into()]);
    ui.pump_frame();
    assert!(ui.drawn_texts().contains(&"short"));
}

#[test]
fn shortened_text_follows_a_signal_the_formatter_reads() {
    let rows = signal(vec![1u32]);
    let suffix = signal("x".repeat(80));
    let mut ui = TestApp::builder().size(200, 200).mount(|| {
        list(rows, |row| *row).format_label(move |row| format!("{row} {}", suffix.get()))
    });
    suffix.set("y".repeat(80));
    ui.pump_frame();
    assert!(
        ui.drawn_texts()
            .iter()
            .any(|t| t.starts_with("1 y") && t.ends_with("...")),
        "{:?}",
        ui.drawn_texts()
    );
}

struct CountingMeasurer(Rc<Cell<usize>>);
impl sagui_core::render::TextMeasurer for CountingMeasurer {
    fn measure_text(&self, text: &str, size: f64) -> Size {
        self.0.set(self.0.get() + 1);
        Size::new(text.chars().count() as f64 * size * 0.56, size * 1.25)
    }
}

#[test]
fn unchanged_table_text_is_not_measured_again() {
    let rows = signal((0..100u32).collect::<Vec<_>>());
    let calls = Rc::new(Cell::new(0));
    let mut ui = TestApp::builder()
        .size(200, 200)
        .text_measurer(CountingMeasurer(calls.clone()))
        .mount(|| list(rows, |row| *row).format_label(|row| format!("{row} {LONG}")));
    calls.set(0);
    ui.move_to(Point::new(20., 20.));
    assert_eq!(calls.get(), 0, "hover must not measure");
    // Arranging again with the same rows and width costs only the metrics probe.
    ui.resize(200, 200);
    assert!(calls.get() <= 1, "{} measurements", calls.get());
}

#[test]
fn custom_cells_line_up_with_text_cells_and_headers() {
    let rows = signal(vec![1u32]);
    let ui = TestApp::builder().size(400, 200).mount(|| {
        table(rows, |row| *row).columns([
            Column::computed("Plain", |_| "text".into()),
            Column::view("Custom", |_| label("view")).as_text(|_| "custom".into()),
        ])
    });
    let plain = drawn_at(&ui, "text");
    let custom = drawn_at(&ui, "view");
    let column = drawn_at(&ui, "Custom").x - drawn_at(&ui, "Plain").x;
    assert_eq!(plain.x, drawn_at(&ui, "Plain").x);
    assert_eq!(custom.x, plain.x + column);
    assert_eq!(custom.y, plain.y);
}

#[test]
fn by_text_sees_a_row_and_the_text_in_it_as_one_match() {
    let rows = signal(vec![(1u32, "Ada"), (2, "Grace")]);
    let selected = signal(None::<u32>);
    let mut ui = TestApp::builder().size(400, 400).mount(|| {
        vstack((
            table(rows, |row| row.0)
                .columns([Column::text("Name", |row: &(u32, &'static str)| row.1)])
                .selected(selected)
                .height(120),
            list(rows, |row| row.0)
                .label(|row| row.1)
                .item(|row| label(move || row.with(|row| row.1.to_owned())))
                .height(80),
            table(rows, |row| row.0)
                .columns([Column::view("Custom", |row: Row<(u32, &'static str)>| {
                    label(row.with(|row| format!("cell {}", row.1)))
                })
                .as_text(|row| format!("cell {}", row.1))])
                .height(120),
        ))
    });
    assert_eq!(ui.by_text("cell Ada").resolve().node.role(), Role::GridCell);
    ui.by_text("cell Ada").click();
    // The table cell and the list option are two places.
    ui.by_text("Ada").expect_count(2);
    ui.by_text("cell Grace").expect_count(1);
}

#[test]
fn by_text_returns_the_most_specific_interactive_owner() {
    let rows = signal(vec![1u32]);
    let pressed = signal(false);
    let mut ui = TestApp::builder().mount(|| {
        table(rows, |row| *row).columns([Column::view("Act", move |_| {
            button("Open").on_click(move || pressed.set(true))
        })
        .as_text(|_| "Open".into())])
    });
    assert_eq!(ui.by_text("Open").resolve().node.role(), Role::Button);
    ui.by_text("Open").click();
    assert!(pressed.get());

    let mut ui = TestHarness::new(list(rows, |row| *row).format_label(|_| "Only".into()));
    assert_eq!(
        ui.by_text("Only").resolve().node.role(),
        Role::ListBoxOption
    );
}

#[test]
fn equal_text_in_two_rows_stays_ambiguous() {
    let rows = signal(vec![1u32, 2]);
    let mut ui = TestHarness::new(
        table(rows, |row| *row).columns([Column::computed("Name", |_| "Same".into())]),
    );
    ui.by_text("Same").expect_count(2);
    let error = message(|| ui.by_text("Same").click());
    assert!(error.contains("found 2"), "{error}");
}

#[test]
fn failed_locators_list_a_few_matches_with_paths() {
    let rows = signal((0..30u32).collect::<Vec<_>>());
    let mut ui = TestApp::builder().size(400, 1200).mount(|| {
        table(rows, |row| *row).columns([Column::computed("Name", |row| format!("item {row}"))])
    });
    let missing = message(|| ui.by_text("item 3x").click());
    assert!(missing.contains("No match"), "{missing}");
    assert!(
        missing.contains("Grid > Row \"item 3\" > GridCell \"item 3\""),
        "{missing}"
    );
    assert!(missing.contains("ui.dump()"), "{missing}");
    assert!(missing.lines().count() <= 14, "{missing}");

    let many = message(|| _ = ui.by_role(Role::GridCell).resolve());
    assert!(
        many.contains("found 30") && many.contains("20 more"),
        "{many}"
    );
    assert!(many.lines().count() <= 14, "{many}");
}
