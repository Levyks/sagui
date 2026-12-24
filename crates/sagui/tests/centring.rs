//! `h_align` places a child of a column across its width.
#![cfg(feature = "headless")]
use sagui::headless::TestApp;
use sagui::prelude::*;

/// Where "A" starts and ends in a window 480 wide.
fn span(view: impl FnOnce() -> AnyView + 'static) -> (f64, f64) {
    let mut ui = TestApp::builder().size(480, 100).mount(view);
    ui.run_until_idle();
    let bounds = ui.by_text("A").bounds();
    (bounds.x0, bounds.x1)
}

/// 100 wide, with the text across it.
fn body() -> impl View {
    col![text("A").fill_width()].width(100)
}

/// Sizes itself to the 100 wide child inside.
fn natural() -> impl View {
    col![col![text("A").fill_width()].width(100)]
}

#[test]
fn a_child_of_a_column_is_placed_at_its_own_size_where_it_asks() {
    for (align, expected) in [
        (Alignment::Start, (0., 100.)),
        (Alignment::Center, (190., 290.)),
        (Alignment::End, (380., 480.)),
    ] {
        let found = span(move || col![natural().h_align(align)].fill_width().boxed());
        assert_eq!(found, expected, "{align:?}");
        // With a maximum, it is still its own size that is placed.
        let found = span(move || {
            col![natural().max_width(300.).h_align(align)]
                .fill_width()
                .boxed()
        });
        assert_eq!(found, expected, "{align:?} with max_width");
        // The child's own setting goes before the column's.
        for column in [Alignment::Start, Alignment::Center, Alignment::Stretch] {
            let found = span(move || {
                col![natural().h_align(align)]
                    .align(column)
                    .fill_width()
                    .boxed()
            });
            assert_eq!(found, expected, "{align:?} in a {column:?} column");
        }
        // A frame of its own width is placed too.
        let found = span(move || col![body().h_align(align)].fill_width().boxed());
        assert_eq!(found, expected, "{align:?} framed");
    }
}

#[test]
fn a_child_that_fills_the_width_is_centred_at_its_maximum() {
    for (window, expected) in [(480., (90., 390.)), (200., (0., 200.))] {
        let mut ui = TestApp::builder().size(window, 100).mount(|| {
            col![
                col![text("A").fill_width()]
                    .fill_width()
                    .max_width(300.)
                    .h_align(Alignment::Center)
            ]
            .fill_width()
        });
        ui.run_until_idle();
        let bounds = ui.by_text("A").bounds();
        assert_eq!((bounds.x0, bounds.x1), expected, "window {window}");
    }
}
