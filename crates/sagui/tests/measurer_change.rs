//! A window which moves to another renderer measures with another font
//! service. Everything drawn then has to be measured again.
#![cfg(feature = "headless")]

use sagui::{
    core::{render::TextMeasurer, style::FontSpec},
    headless::TestApp,
    prelude::*,
};

/// Every character `.0` times the font size wide.
struct Pitch(f64);

impl TextMeasurer for Pitch {
    fn measure_text(&self, text: &str, font_size: f64) -> Size {
        Size::new(
            text.chars().count() as f64 * font_size * self.0,
            font_size * (self.0 + 0.7),
        )
    }

    fn measure_text_styled(&self, text: &str, font_size: f64, _: &FontSpec) -> Size {
        self.measure_text(text, font_size)
    }
}

const NARROW: f64 = 0.45;
const WIDE: f64 = 0.8;

fn app<V: View>(measurer: f64, view: V) -> TestApp {
    TestApp::builder()
        .size(600, 300)
        .text_measurer(Pitch(measurer))
        .mount(|| view)
}

fn drawn(app: &TestApp) -> Vec<String> {
    app.commands().iter().map(|c| format!("{c:?}")).collect()
}

/// The frame after the change is the frame of a window which always had the
/// new measurer.
fn check<V: View>(view: impl Fn() -> V) {
    let fresh = app(WIDE, view());
    let changed = app(NARROW, view()).with_text_measurer(Pitch(WIDE));
    assert_eq!(drawn(&changed), drawn(&fresh));
}

const LINES: &str = "fn main() { let wide = 1; }\n    // and a comment below it";

#[derive(Clone)]
struct Item {
    name: String,
    children: Vec<Item>,
}

fn items() -> Vec<Item> {
    vec![Item {
        name: "a folder".into(),
        children: vec![Item {
            name: "a file inside it".into(),
            children: Vec::new(),
        }],
    }]
}

#[test]
fn labels() {
    check(|| vstack((label("monospace label").monospace(), label("label"))));
}

#[test]
fn text_blocks() {
    check(|| {
        vstack((
            text_block("a block which is long enough to wrap onto another line of the window, twice over if wide").wrap(),
            markup_text_block(vec![
                Run::new("let wide = ").monospace(),
                Run::new("\"mmmmmmmm\";").monospace(),
            ]),
        ))
    });
}

#[test]
fn text_boxes() {
    check(|| {
        vstack((
            text_box(signal(String::from("a single line"))),
            multi_line_text_box(signal(String::from(LINES))),
        ))
    });
}

#[test]
fn code_boxes() {
    check(|| code_box(LINES).line_numbers(true));
    check(|| code_box(LINES));
}

#[test]
fn tables() {
    check(|| {
        table(signal(vec![1u32, 2]), |&n| n).columns([
            Column::text("Name", |_: &u32| "a cell of text").width(200.),
            Column::text("Other", |_: &u32| "more text").width(200.),
        ])
    });
}

#[test]
fn trees() {
    check(|| {
        tree(signal(items()), |i| i.name.clone())
            .children(|i| &i.children)
            .label(|i| &i.name)
    });
}

#[test]
fn lists_and_buttons() {
    check(|| {
        vstack((
            list(signal(vec![1u32, 2]), |&n| n)
                .label(|_| "an entry of the list")
                .height(100.),
            hstack((
                button("A button"),
                checkbox("A box", signal(true)),
                badge("new"),
            )),
        ))
    });
}

const LONG: &str = "a name much too long for the narrow column it was given here";

#[test]
fn shortened_tree_labels() {
    check(|| {
        tree(
            signal(vec![Item {
                name: LONG.into(),
                children: Vec::new(),
            }]),
            |i| i.name.clone(),
        )
        .children(|i| &i.children)
        .label(|i| &i.name)
        .width(220.)
    });
}

#[test]
fn shortened_cells_and_headings() {
    check(|| {
        table(signal(vec![1u32]), |&n| n)
            .columns([Column::text(LONG, |_: &u32| LONG).width(120.)])
            .width(220.)
    });
}

#[test]
fn shortened_names_elsewhere() {
    check(|| {
        vstack((
            list(signal(vec![1u32]), |&n| n).label(|_| LONG).height(60.),
            select(signal(vec![1u32]), |&n| n)
                .label(|_| LONG)
                .selected(signal(Some(1))),
            label(LONG),
            button(LONG),
        ))
        .width(220.)
    });
}

/// Selection and caret are drawn from the offsets of the characters.
#[test]
fn selections_in_a_code_box() {
    let select = |app: &mut TestApp| {
        app.click_at(Point::new(20., 10.));
        app.press_key(Key::Char('a'), Modifiers::CTRL);
    };
    let mut fresh = app(WIDE, code_box(LINES));
    select(&mut fresh);
    let mut changed = app(NARROW, code_box(LINES));
    select(&mut changed);
    let changed = changed.with_text_measurer(Pitch(WIDE));
    assert_eq!(drawn(&changed), drawn(&fresh));
}

/// Rows out of sight keep the height they had, which only the scroll bar shows.
#[test]
fn rows_of_views_which_wrap() {
    let view = || virtual_list(40, |i| text_block(format!("{i}: {LONG}")).wrap()).width(220.);
    let texts = |app: &TestApp| {
        let mut all = drawn(app);
        all.retain(|c| c.starts_with("DrawText"));
        all
    };
    let changed = app(NARROW, view()).with_text_measurer(Pitch(WIDE));
    assert_eq!(texts(&changed), texts(&app(WIDE, view())));
}

#[test]
fn other_controls() {
    check(|| {
        vstack((
            radio_group(["First choice", "Second"], signal("Second")),
            segmented(["Day", "Week", "Month"], signal("Week")),
            breadcrumbs(vec![crumb("Home"), crumb("A folder"), crumb("A file")]),
            numeric_up_down(signal(1234567i32)),
            table(signal(vec![1u32]), |&n| n)
                .columns([Column::text("Name", |_: &u32| "x")
                    .width(200.)
                    .footer(|rows| format!("{} rows in total", rows.count()))])
                .height(100.),
        ))
    });
}
