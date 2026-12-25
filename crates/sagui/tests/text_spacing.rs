//! Tabular digits and letter spacing on the widgets which show text.
#![cfg(feature = "headless")]

use sagui::{
    core::{
        render::RenderCommand,
        style::{FontSpec, FontWeight},
    },
    headless::TestApp,
    prelude::*,
};

/// The text, place, size and face of everything drawn.
fn texts(ui: &TestApp) -> Vec<(String, Point, f64, FontSpec)> {
    ui.commands()
        .iter()
        .filter_map(|command| match command {
            RenderCommand::DrawText {
                text,
                origin,
                font_size,
                font,
                ..
            } => Some((text.clone(), *origin, *font_size, font.clone())),
            _ => None,
        })
        .collect()
}

fn drawn(ui: &TestApp, wanted: &str) -> (Point, f64, FontSpec) {
    texts(ui)
        .into_iter()
        .find(|(text, ..)| text == wanted)
        .map(|(_, at, size, font)| (at, size, font))
        .unwrap_or_else(|| panic!("{wanted} is not drawn: {:?}", texts(ui)))
}

#[test]
fn label_and_text_block_take_digits_spacing_and_a_number_weight() {
    let ui = TestApp::builder().size(300, 200).mount(|| {
        col![
            label("12")
                .tabular_digits()
                .letter_spacing(50)
                .font_weight(FontWeight::Number(550)),
            text_block("34")
                .tabular_digits()
                .letter_spacing(-20)
                .font_weight(FontWeight::Number(450)),
        ]
    });
    let (_, _, label) = drawn(&ui, "12");
    assert!(label.tabular);
    assert_eq!((label.spacing, label.weight.value()), (50, 550));
    let (_, _, block) = drawn(&ui, "34");
    assert!(block.tabular);
    assert_eq!((block.spacing, block.weight.value()), (-20, 450));
}

#[test]
fn spacing_widens_a_label_and_follows_a_signal() {
    let spacing = signal(0i16);
    let mut ui = TestApp::builder()
        .size(600, 100)
        .mount(move || row![label("abcdef").letter_spacing(spacing), label("next")]);
    let narrow = drawn(&ui, "next").0.x;
    spacing.set(500);
    ui.run_until_idle();
    let (_, size, font) = drawn(&ui, "abcdef");
    assert_eq!(font.spacing, 500);
    // Six characters, each with half the size after it.
    assert!((drawn(&ui, "next").0.x - narrow - 3. * size).abs() < 1.5);
}

#[test]
fn a_middle_cut_counts_spacing() {
    const LONG: &str = "abcdefghijklmnopqrstuvwxyz";
    let kept = |spacing: i16| {
        let ui = TestApp::builder().size(400, 100).mount(move || {
            label(LONG)
                .letter_spacing(spacing)
                .trimming(TextTrimming::MiddleEllipsis)
                .width(100.)
        });
        let cut = texts(&ui).remove(0).0;
        assert!(cut.contains("..."), "{cut}");
        cut.len()
    };
    assert!(kept(300) < kept(0));
}

#[test]
fn wrapping_counts_spacing() {
    let lines = |spacing: i16| {
        let ui = TestApp::builder().size(400, 300).mount(move || {
            text_block("one two three four five six seven")
                .letter_spacing(spacing)
                .wrapping(TextWrapping::Wrap)
                .width(160.)
        });
        texts(&ui).len()
    };
    assert!(lines(400) > lines(0));
}

#[test]
fn the_mnemonic_underline_counts_spacing() {
    let underline = |spacing: i16| {
        let ui = TestApp::builder()
            .size(400, 100)
            .mount(move || access_text("abc_d").letter_spacing(spacing));
        ui.commands()
            .iter()
            .find_map(|command| match command {
                RenderCommand::DrawLine { p0, p1, .. } => Some((p0.x, p1.x - p0.x)),
                _ => None,
            })
            .expect("an underline")
    };
    let ((plain, width), (spaced, wider)) = (underline(0), underline(500));
    let size = 0.5
        * TestApp::builder()
            .size(400, 100)
            .mount(|| label("d"))
            .commands()
            .iter()
            .find_map(|command| match command {
                RenderCommand::DrawText { font_size, .. } => Some(*font_size),
                _ => None,
            })
            .expect("a text");
    assert!((spaced - plain - 3. * size).abs() < 0.5);
    assert!((wider - width - size).abs() < 0.5);
}

#[derive(Clone)]
struct Order {
    id: u32,
    code: String,
    total: u32,
}

#[test]
fn number_columns_are_tabular_and_columns_take_spacing() {
    let rows = signal(vec![
        Order {
            id: 1,
            code: "A-11".into(),
            total: 111,
        },
        Order {
            id: 2,
            code: "B-22".into(),
            total: 222,
        },
    ]);
    let ui = TestApp::builder().size(500, 300).mount(move || {
        table(rows, |o: &Order| o.id).columns([
            Column::text("Code", |o: &Order| &o.code).letter_spacing(60),
            Column::number("Total", |o: &Order| o.total)
                .footer(|orders| orders.map(|o| o.total).sum::<u32>().to_string()),
        ])
    });
    let code = drawn(&ui, "A-11").2;
    assert_eq!((code.tabular, code.spacing), (false, 60));
    assert!(drawn(&ui, "111").2.tabular);
    let total = drawn(&ui, "333").2;
    assert!(total.tabular);
    assert_eq!(total.weight, FontWeight::Semibold);
    assert_eq!(drawn(&ui, "Total").2.spacing, 0);
}

#[test]
fn a_cell_is_cut_and_a_column_sized_by_its_spacing() {
    let rows = signal(vec![Order {
        id: 1,
        code: "abcdefghijklmnop".into(),
        total: 5,
    }]);
    let shown = |spacing: i16| {
        let ui = TestApp::builder().size(500, 200).mount(move || {
            table(rows, |o: &Order| o.id).columns([
                Column::text("Code", |o: &Order| &o.code)
                    .letter_spacing(spacing)
                    .width(150),
                Column::number("Total", |o: &Order| o.total),
            ])
        });
        let cell = texts(&ui)
            .into_iter()
            .find(|(text, ..)| text.starts_with("abc"))
            .expect("the cell");
        cell.0
    };
    assert!(shown(400).len() < shown(0).len());

    let second = |spacing: i16| {
        let ui = TestApp::builder().size(900, 200).mount(move || {
            table(rows, |o: &Order| o.id).columns([
                Column::text("Code", |o: &Order| &o.code)
                    .letter_spacing(spacing)
                    .auto_width(),
                Column::text("Next", |_: &Order| "x").width(80),
            ])
        });
        drawn(&ui, "x").0.x
    };
    assert!(second(500) > second(0) + 50.);
}

#[test]
fn search_marks_are_placed_with_the_column_face() {
    let rows = signal(vec![Order {
        id: 1,
        code: "abcdef".into(),
        total: 5,
    }]);
    let marked = |spacing: i16| {
        let ui = TestApp::builder().size(500, 200).mount(move || {
            table(rows, |o: &Order| o.id)
                .columns([Column::text("Code", |o: &Order| &o.code).letter_spacing(spacing)])
                .filter_text(signal("cd".to_owned()))
        });
        let (start, size, font) = drawn(&ui, "ab");
        let (mark, _, strong) = drawn(&ui, "cd");
        assert_eq!((font.spacing, strong.spacing), (spacing, spacing));
        (mark.x - start.x, size)
    };
    let (plain, _) = marked(0);
    let (spaced, size) = marked(500);
    assert!((spaced - plain - size).abs() < 0.5, "{plain} {spaced}");
}

#[test]
fn a_metric_card_value_has_tabular_digits() {
    let ui = TestApp::builder()
        .size(300, 200)
        .mount(|| metric_card("Orders", "1,204"));
    assert!(drawn(&ui, "1,204").2.tabular);
    assert!(!drawn(&ui, "Orders").2.tabular);
}
