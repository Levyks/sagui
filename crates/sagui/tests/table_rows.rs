//! Tables on a page and in a card: opening rows with one click, a height by
//! rows, no frame, tinted rows, and the wheel over widgets with nothing to
//! scroll.
#![cfg(feature = "headless")]
use sagui::{
    core::{
        accesskit::Role,
        color::Brush,
        render::RenderCommand,
        style::{FontWeight, TextStyle, Theme},
        touch::TouchPhase,
        tree::{CursorType, UiTree, View},
    },
    headless::TestApp,
    prelude::*,
};
use std::{cell::RefCell, rc::Rc};

type Opened = Rc<RefCell<Vec<u32>>>;

fn people(count: u32) -> RwSignal<Vec<(u32, String)>> {
    signal((0..count).map(|id| (id, format!("Person {id}"))).collect())
}

fn name() -> Column<(u32, String)> {
    Column::text("Name", |p: &(u32, String)| &p.1)
}

fn number() -> Column<(u32, String)> {
    Column::number("Id", |p: &(u32, String)| p.0)
}

fn opening(rows: RwSignal<Vec<(u32, String)>>, opened: &Opened) -> Table<(u32, String), u32> {
    let opened = opened.clone();
    table(rows, |p| p.0)
        .on_activate(move |id| opened.borrow_mut().push(id))
        .activate_on_click()
}

fn table_bounds(ui: &mut TestApp) -> Rect {
    ui.by_role(Role::Grid).bounds()
}

fn row(ui: &mut TestApp, name: &str) -> Rect {
    ui.by_role(Role::Row).name(name).bounds()
}

fn cell(ui: &mut TestApp, name: &str) -> Point {
    let row = row(ui, name);
    Point::new(row.x0 + 40., row.center().y)
}

#[test]
fn one_click_or_tap_activates_and_a_double_click_only_once() {
    let opened = Opened::default();
    let mut ui = TestApp::builder()
        .size(400, 300)
        .mount(|| opening(people(3), &opened).columns([name()]));
    let at = cell(&mut ui, "Person 1");
    ui.click_at(at);
    assert_eq!(*opened.borrow(), [1]);
    ui.advance_time(std::time::Duration::from_secs(1));
    ui.double_click_at(at);
    assert_eq!(*opened.borrow(), [1, 1]);
    ui.advance_time(std::time::Duration::from_secs(1));
    let at = cell(&mut ui, "Person 2");
    ui.tap_at(at);
    assert_eq!(*opened.borrow(), [1, 1, 2]);
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(*opened.borrow(), [1, 1, 2, 2]);
}

#[test]
fn without_the_option_a_click_only_selects() {
    let opened = Opened::default();
    let log = opened.clone();
    let mut ui = TestApp::builder().size(400, 300).mount(|| {
        table(people(3), |p| p.0)
            .columns([name()])
            .on_activate(move |id| log.borrow_mut().push(id))
    });
    let at = cell(&mut ui, "Person 1");
    ui.click_at(at);
    assert!(opened.borrow().is_empty());
    ui.advance_time(std::time::Duration::from_secs(1));
    ui.double_click_at(at);
    assert_eq!(*opened.borrow(), [1]);
}

#[test]
fn controls_modifiers_drags_and_scrolling_do_not_activate() {
    let opened = Opened::default();
    let pressed = signal(0);
    let checked = signal(false);
    let selected = signal(None::<u32>);
    let mut ui = TestApp::builder().size(500, 300).mount(|| {
        opening(people(30), &opened)
            .selected(selected)
            .disabled_if(|p| p.0 == 2)
            .columns([
                name(),
                Column::view("Do", move |_: Row<(u32, String)>| {
                    button("Go").on_click(move || pressed.update(|n| *n += 1))
                }),
                Column::view("Keep", move |_: Row<(u32, String)>| {
                    checkbox("", checked).accessible_label("Keep")
                }),
            ])
    });
    let go = ui.row("Person 1").button("Go").bounds().center();
    ui.click_at(go);
    assert_eq!(pressed.get(), 1);
    let keep = ui.row("Person 1").checkbox("Keep").bounds();
    ui.advance_time(std::time::Duration::from_secs(1));
    ui.click_at(Point::new(keep.x0 + 8., keep.center().y));
    assert!(checked.get());
    assert!(opened.borrow().is_empty(), "{:?}", opened.borrow());
    assert_eq!(selected.get(), None, "a control's press selects nothing");

    let at = cell(&mut ui, "Person 1");
    ui.click_at_with_modifiers(at, Modifiers::CTRL);
    ui.advance_time(std::time::Duration::from_secs(1));
    ui.click_at_with_modifiers(at, Modifiers::SHIFT);
    ui.advance_time(std::time::Duration::from_secs(1));
    ui.drag(at, Point::new(at.x + 60., at.y));
    ui.advance_time(std::time::Duration::from_secs(1));
    let disabled = cell(&mut ui, "Person 2");
    ui.click_at(disabled);
    // A column resized.
    let title = ui.by_role(Role::ColumnHeader).name("Name").bounds();
    let edge = Point::new(title.x1, title.center().y);
    ui.drag(edge, Point::new(edge.x - 20., edge.y));
    // A finger that scrolls.
    let from = cell(&mut ui, "Person 4");
    ui.touch(TouchPhase::Started, 0, from);
    ui.touch(TouchPhase::Moved, 0, Point::new(from.x, from.y - 40.));
    ui.touch(TouchPhase::Moved, 0, Point::new(from.x, from.y - 80.));
    ui.touch(TouchPhase::Ended, 0, Point::new(from.x, from.y - 80.));
    assert!(opened.borrow().is_empty(), "{:?}", opened.borrow());
}

#[test]
fn a_check_column_ticks_without_activating() {
    let opened = Opened::default();
    let mut ui = TestApp::builder()
        .size(400, 300)
        .mount(|| opening(people(3), &opened).columns([Column::check(), name()]));
    let row = row(&mut ui, "Person 1");
    ui.click_at(Point::new(row.x0 + 12., row.center().y));
    assert!(opened.borrow().is_empty());
}

#[test]
fn a_screen_reader_click_activates() {
    let opened = Opened::default();
    let mut ui = TestApp::builder()
        .size(400, 300)
        .mount(|| opening(people(3), &opened).columns([name()]));
    ui.by_role(Role::Row).name("Person 1").click();
    assert_eq!(*opened.borrow(), [1]);
}

fn cursor_over(view: impl View, pos: Point) -> CursorType {
    let mut tree = UiTree::new();
    let root = tree.mount(|tree| view.build(tree));
    tree.set_root(root);
    tree.layout(Size::new(400., 300.));
    tree.dispatch_event(&sagui::core::event::Event::PointerMove {
        pos,
        modifiers: Modifiers::empty(),
    });
    tree.active_cursor()
}

#[test]
fn a_hand_cursor_shows_only_over_rows_that_open() {
    let row = Point::new(50., 50.);
    let header = Point::new(50., 10.);
    let opened = Opened::default();
    let table_of = || opening(people(3), &opened).columns([name()]);
    assert_eq!(cursor_over(table_of(), row), CursorType::Pointer);
    assert_eq!(cursor_over(table_of(), header), CursorType::Default);
    let below = Point::new(50., 280.);
    assert_eq!(cursor_over(table_of(), below), CursorType::Default);
    let off = table_of().disabled_if(|_| true);
    assert_eq!(cursor_over(off, row), CursorType::Default);
    let silent = table(people(3), |p| p.0)
        .columns([name()])
        .activate_on_click();
    assert_eq!(cursor_over(silent, row), CursorType::Default);
}

/// The table's height inside a page that gives endless height, and the height
/// its header and `rows` rows of the theme need.
fn on_a_page<V: View + 'static>(view: impl FnOnce() -> V) -> TestApp {
    let mut ui = TestApp::builder()
        .size(400, 600)
        .mount(|| scroll_viewer(col![view()]));
    ui.pump_frame();
    ui
}

fn exact(rows: f64) -> f64 {
    let theme = Theme::default();
    (f64::from(theme.table.header_height) + rows * f64::from(theme.row.height) + 2.).ceil()
}

#[test]
fn max_rows_makes_a_table_as_tall_as_its_rows() {
    let rows = people(3);
    let mut ui = on_a_page(|| table(rows, |p| p.0).columns([name()]).max_rows(5));
    let height = table_bounds(&mut ui).height();
    assert!((height - exact(3.)).abs() <= 1., "{height}");
    rows.set(people(20).get());
    ui.pump_frame();
    let height = table_bounds(&mut ui).height();
    assert!((height - exact(5.)).abs() <= 1., "{height}");
    rows.set(Vec::new());
    ui.pump_frame();
    let bounds = table_bounds(&mut ui);
    assert!(bounds.height() >= exact(2.) - 1., "{bounds:?}");
    ui.expect_text("No items");
}

#[test]
fn max_rows_counts_footer_wrapping_heights_groups_and_the_scroll_bar() {
    let footed = || name().footer(|rows| rows.count().to_string());
    let mut ui = on_a_page(|| table(people(2), |p| p.0).columns([footed()]).max_rows(5));
    let height = table_bounds(&mut ui).height();
    assert!((height - exact(3.)).abs() <= 1., "footer {height}");

    let mut ui = on_a_page(|| {
        table(people(4), |p| p.0)
            .columns([name()])
            .row_heights(|p| 40. + 10. * f64::from(p.0))
            .max_rows(3)
    });
    let header = f64::from(Theme::default().table.header_height);
    let height = table_bounds(&mut ui).height();
    assert!(
        (height - (header + 150. + 2.)).abs() <= 1.,
        "heights {height}"
    );

    let long = signal(vec![(0, "word ".repeat(60))]);
    let mut ui = on_a_page(|| table(long, |p| p.0).columns([name().wrap()]).max_rows(3));
    ui.pump_frame();
    let height = table_bounds(&mut ui).height();
    let row = row(&mut ui, &"word ".repeat(60)).height();
    assert!(row > 80., "not wrapped: {row}");
    assert!(
        (height - (header + row + 2.)).abs() <= 2.,
        "wrapped {height} {row}"
    );

    let mut ui = on_a_page(|| {
        table(people(4), |p| p.0)
            .columns([name()])
            .group_by(|p| format!("Group {}", p.0 % 2))
            .max_rows(10)
    });
    let height = table_bounds(&mut ui).height();
    assert!((height - exact(6.)).abs() <= 1., "groups {height}");

    let mut ui = on_a_page(|| {
        table(people(2), |p| p.0)
            .columns([name().width(300), number().width(300)])
            .max_rows(5)
    });
    let height = table_bounds(&mut ui).height();
    assert!(
        height > exact(2.) + 8. && height < exact(2.) + 24.,
        "bar {height}"
    );
}

#[test]
fn max_rows_outside_a_scroll_view_and_in_too_little_room() {
    let mut ui = TestApp::builder().size(400, 600).mount(|| {
        col![
            table(people(2), |p| p.0).columns([name()]).max_rows(5),
            text("After")
        ]
    });
    let bounds = table_bounds(&mut ui);
    assert!((bounds.height() - exact(2.)).abs() <= 1., "{bounds:?}");
    let after = ui.by_role(Role::Label).name("After").bounds();
    assert!(after.y0 >= bounds.y1 && after.y0 < bounds.y1 + 30.);

    let mut ui = TestApp::builder()
        .size(400, 100)
        .mount(|| table(people(50), |p| p.0).columns([name()]).max_rows(20));
    assert!(table_bounds(&mut ui).height() <= 100.);
}

fn tints(ui: &TestApp) -> usize {
    ui.commands()
        .iter()
        .filter(
            |c| matches!(c, RenderCommand::FillRect { brush: Brush::Solid(c), .. } if c.a == 34),
        )
        .count()
}

#[test]
fn a_row_tone_tints_rows_and_follows_signals() {
    let limit = signal(2);
    let mut ui = TestApp::builder().size(400, 300).mount(|| {
        table(people(3), |p| p.0)
            .columns([name()])
            .row_tone(move |p| (p.0 >= limit.get()).then_some(BadgeTone::Warning))
    });
    assert_eq!(tints(&ui), 1);
    let at = cell(&mut ui, "Person 2");
    ui.click_at(at);
    assert_eq!(tints(&ui), 1, "still there under the selection");
    limit.set(0);
    ui.pump_frame();
    assert_eq!(tints(&ui), 3);
}

#[test]
fn a_frameless_table_has_its_rows_at_its_edges() {
    let mut ui = TestApp::builder()
        .size(400, 300)
        .mount(|| table(people(2), |p| p.0).columns([name()]).frameless());
    let (table, row) = (table_bounds(&mut ui), row(&mut ui, "Person 0"));
    assert_eq!((row.x0, row.x1), (table.x0, table.x1));
}

#[test]
fn header_style_and_cell_padding_change_one_table() {
    let mut ui = TestApp::builder().size(400, 300).mount(|| {
        table(people(1), |p| p.0)
            .columns([name()])
            .frameless()
            .cell_padding(31.)
            .header_style(TextStyle {
                size: 23.,
                line_height: 40.,
                weight: FontWeight::Bold,
            })
    });
    let header = ui.by_role(Role::ColumnHeader).name("Name").bounds();
    assert_eq!(header.height(), 48.);
    let text = |wanted: &str| {
        ui.commands().iter().find_map(|c| match c {
            RenderCommand::DrawText {
                text,
                origin,
                font_size,
                ..
            } if text == wanted => Some((origin.x, *font_size)),
            _ => None,
        })
    };
    assert_eq!(text("Name"), Some((31., 23.)));
    assert_eq!(text("Person 0").map(|t| t.0), Some(31.));
}

/// A page with `view` at the top and more under it, and its position.
fn page<V: View + 'static>(view: impl FnOnce() -> V) -> (TestApp, ScrollHandle) {
    let handle = scroll_handle();
    let mut ui = TestApp::builder().size(400, 300).mount(|| {
        let below = text("below").height(900.);
        scroll_viewer(col![view().height(150.), below]).scroll_handle(handle)
    });
    ui.pump_frame();
    (ui, handle)
}

fn wheel_moves_page<V: View + 'static>(view: impl FnOnce() -> V, what: &str) {
    let (mut ui, handle) = page(view);
    ui.wheel_at(Point::new(100., 70.), 0., -3.);
    ui.pump_frame();
    assert!(handle.offset().y > 0., "{what}: the page did not move");
}

/// Scrolls the widget to its end; the next turn moves the page.
fn wheel_passes_on_at_the_end<V: View + 'static>(view: impl FnOnce() -> V, what: &str) {
    let (mut ui, handle) = page(view);
    let at = Point::new(100., 70.);
    ui.wheel_at(at, 0., -3.);
    ui.pump_frame();
    assert_eq!(handle.offset().y, 0., "{what}: the page moved too soon");
    for _ in 0..100 {
        ui.wheel_at(at, 0., -3.);
        ui.pump_frame();
        if handle.offset().y > 0. {
            return;
        }
    }
    panic!("{what}: the page never moved");
}

#[test]
fn a_wheel_over_a_table_with_nothing_to_scroll_moves_the_page() {
    wheel_moves_page(
        || table(people(2), |p| p.0).columns([name()]),
        "short table",
    );
    wheel_moves_page(
        || table(people(0), |p| p.0).columns([name()]),
        "empty table",
    );
    wheel_passes_on_at_the_end(
        || table(people(20), |p| p.0).columns([name()]),
        "long table",
    );
}

#[test]
fn a_wheel_over_a_list_or_code_box_with_nothing_to_scroll_moves_the_page() {
    wheel_moves_page(|| list(people(2), |p| p.0), "short list");
    wheel_passes_on_at_the_end(|| list(people(30), |p| p.0), "long list");
    wheel_moves_page(|| code_box("one line"), "short code box");
    wheel_passes_on_at_the_end(|| code_box("line\n".repeat(40)), "long code box");
}

/// The square and round fills in the theme's hover colour.
fn hover_fills(ui: &TestApp) -> (Vec<Rect>, usize) {
    let hover: Brush = Theme::default().colors.hover.into();
    let square = ui.commands().iter().filter_map(|c| match c {
        RenderCommand::FillRect { rect, brush } if *brush == hover => Some(*rect),
        _ => None,
    });
    let round = ui
        .commands()
        .iter()
        .filter(|c| matches!(c, RenderCommand::FillRoundedRect { brush, .. } if *brush == hover));
    (square.collect(), round.count())
}

#[test]
fn the_highlight_fills_a_row_and_is_round_only_in_a_corner() {
    let round = (0.0, 0.0, 8.0, 8.0);
    let mut ui = TestApp::builder().size(400, 300).mount(move || {
        let rows = table(people(3), |p| p.0)
            .columns([name().flex(1.0)])
            .max_rows(3)
            .frameless()
            .edge_padding(10.0)
            .corner_radii(round);
        col![rows].stretch()
    });
    let whole = table_bounds(&mut ui);
    let middle = row(&mut ui, "Person 1");
    // Over the padding at the edge too.
    for x in [whole.x0 + 2., middle.center().x, whole.x1 - 2.] {
        ui.move_to(Point::new(x, middle.center().y));
        ui.pump_frame();
        let fill = Rect::new(whole.x0, middle.y0, whole.x1, middle.y1);
        assert_eq!(hover_fills(&ui), (vec![fill], 0));
    }
    let last = row(&mut ui, "Person 2");
    ui.move_to(last.center());
    ui.pump_frame();
    assert_eq!(hover_fills(&ui), (vec![], 1));
}

#[test]
fn only_a_header_that_does_something_lights_up_and_dividers_do_not_interrupt_it() {
    let mut ui = TestApp::builder().size(400, 300).mount(|| {
        table(people(3), |p| p.0).columns([
            name().width(150.0),
            number().width(100.0),
            Column::view("View", |_: Row<(u32, String)>| text("x")).width(100.0),
        ])
    });
    let whole = table_bounds(&mut ui);
    let header = |ui: &mut TestApp, name| ui.by_role(Role::ColumnHeader).name(name).bounds();
    let (first, view) = (header(&mut ui, "Name"), header(&mut ui, "View"));
    let y = first.center().y;
    let mut lit = |x: f64| {
        ui.move_to(Point::new(x, y));
        ui.pump_frame();
        let (square, round) = hover_fills(&ui);
        square.len() + round
    };
    // Every step from the first column through the second, over their divider.
    for step in 0..60 {
        let x = first.center().x + f64::from(step) * 2.;
        assert_eq!(lit(x), 1, "at {x}");
    }
    assert_eq!(lit(view.center().x), 0, "nothing to sort by");
    let columns =
        || table(people(3), |p| p.0).columns([name().width(150.0), number().width(100.0)]);
    let on = Point::new(first.x1 - whole.x0, y - whole.y0);
    assert_eq!(cursor_over(columns(), on), CursorType::ResizeEW);
    let beside = Point::new(first.center().x - whole.x0, y - whole.y0);
    assert_eq!(cursor_over(columns(), beside), CursorType::Default);
}
