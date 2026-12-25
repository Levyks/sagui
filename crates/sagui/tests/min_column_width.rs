//! `uniform_grid(..).min_column_width(..)`: equal columns that wrap.
#![cfg(feature = "headless")]
use sagui::headless::TestApp;
use sagui::prelude::*;

fn cell(name: &'static str, height: f64) -> impl View {
    text(name).height(height)
}

/// Left, top, width and height of each named cell.
fn places(ui: &mut TestApp, names: &[&str]) -> Vec<(f64, f64, f64, f64)> {
    ui.run_until_idle();
    names
        .iter()
        .map(|name| {
            let b = ui.by_text(name).bounds();
            (b.x0, b.y0, b.width(), b.height())
        })
        .collect()
}

fn three() -> impl View {
    col![
        uniform_grid((cell("a", 20.0), cell("b", 50.0), cell("c", 30.0)))
            .min_column_width(100.0)
            .gap(10)
    ]
    .stretch()
}

#[test]
fn columns_are_as_many_as_fit_with_their_gaps() {
    let mut ui = TestApp::builder().size(320, 300).mount(three);
    let at = places(&mut ui, &["a", "b", "c"]);
    assert_eq!(at[0], (0.0, 0.0, 100.0, 20.0));
    assert_eq!(at[1], (110.0, 0.0, 100.0, 50.0));
    assert_eq!(at[2], (220.0, 0.0, 100.0, 30.0));

    // One short of three: two columns, and the second row starts under the
    // tallest of the first.
    ui.resize(319, 300);
    let at = places(&mut ui, &["a", "b", "c"]);
    assert_eq!(at[0], (0.0, 0.0, 154.5, 20.0));
    assert_eq!(at[1], (164.5, 0.0, 154.5, 50.0));
    assert_eq!(at[2], (0.0, 60.0, 154.5, 30.0));

    // Narrower than the minimum, there is one column of what there is.
    ui.resize(80, 300);
    let at = places(&mut ui, &["a", "b", "c"]);
    assert_eq!(at[0], (0.0, 0.0, 80.0, 20.0));
    assert_eq!(at[1], (0.0, 30.0, 80.0, 50.0));
    assert_eq!(at[2], (0.0, 90.0, 80.0, 30.0));
}

#[test]
fn hidden_children_and_the_column_limit_count() {
    let shown = signal(true);
    let limit = signal(0usize);
    let mut ui = TestApp::builder().size(1000, 300).mount(move || {
        col![
            uniform_grid((
                cell("a", 20.0),
                cell("b", 20.0).visible(shown),
                cell("c", 20.0)
            ))
            .min_column_width(100.0)
            .columns(limit)
        ]
        .stretch()
    });
    assert_eq!(places(&mut ui, &["a"])[0].2, 1000.0 / 3.0);

    // Never more columns than there are visible children.
    shown.set(false);
    let at = places(&mut ui, &["a", "c"]);
    assert_eq!(at[0], (0.0, 0.0, 500.0, 20.0));
    assert_eq!(at[1], (500.0, 0.0, 500.0, 20.0));

    limit.set(1);
    let at = places(&mut ui, &["a", "c"]);
    assert_eq!(at[0], (0.0, 0.0, 1000.0, 20.0));
    assert_eq!(at[1], (0.0, 20.0, 1000.0, 20.0));
}

#[test]
fn fractional_widths_at_125_percent_keep_their_columns() {
    let mut ui = TestApp::builder().size(320, 300).scale(1.25).mount(|| {
        col![
            uniform_grid((cell("a", 20.0), cell("b", 20.0), cell("c", 20.0)))
                .min_column_width(100.3)
                .gap(9.6)
        ]
        .stretch()
    });
    let at = places(&mut ui, &["a", "b", "c"]);
    assert_eq!(at[2].1, 0.0, "{at:?}");
    assert!((at[2].0 + at[2].2 - 320.0).abs() < 1.0, "{at:?}");
    assert!((at[0].2 - at[2].2).abs() < 1.0, "{at:?}");
    ui.expect_no_overflow();
}

#[test]
fn an_endless_width_gives_each_child_a_column() {
    let mut ui = TestApp::builder().size(200, 300).mount(|| {
        scroll_viewer(
            uniform_grid((cell("a", 20.0), cell("b", 20.0), cell("c", 20.0)))
                .min_column_width(100.0)
                .gap(10),
        )
        .horizontal()
    });
    let at = places(&mut ui, &["a", "b", "c"]);
    assert_eq!((at[0].0, at[0].2), (0.0, 100.0), "{at:?}");
    assert_eq!((at[1].0, at[2].0), (110.0, 220.0), "{at:?}");
}
