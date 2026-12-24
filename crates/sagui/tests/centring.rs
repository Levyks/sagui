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

/// Where "A" starts and ends down the window.
fn down(view: impl FnOnce() -> AnyView + 'static) -> (f64, f64) {
    let mut ui = TestApp::builder().size(300, 100).mount(view);
    ui.run_until_idle();
    let bounds = ui.by_text("A").bounds();
    (bounds.y0, bounds.y1)
}

/// 40 by 20, sizing itself to the text inside.
fn small() -> impl View {
    col![text("A").frame_size(40, 20)]
}

#[test]
fn a_child_of_a_row_is_placed_at_its_own_size_where_it_asks() {
    for (align, expected) in [
        (Alignment::Start, (0., 20.)),
        (Alignment::Center, (40., 60.)),
        (Alignment::End, (80., 100.)),
    ] {
        for row_align in [Alignment::Start, Alignment::Center, Alignment::Stretch] {
            let found = down(move || {
                row![small().v_align(align)]
                    .align(row_align)
                    .frame_height(100)
                    .boxed()
            });
            assert_eq!(found, expected, "{align:?} in a {row_align:?} row");
        }
    }
}

#[test]
fn a_child_of_a_wrapping_line_is_placed_where_it_asks() {
    for (align, expected) in [
        (Alignment::Start, (0., 20.)),
        (Alignment::Center, (40., 60.)),
        (Alignment::End, (80., 100.)),
    ] {
        for line in [Alignment::Start, Alignment::Center, Alignment::Stretch] {
            let found = down(move || {
                wrap_panel((text("tall").frame_size(40, 100), small().v_align(align)))
                    .align(line)
                    .boxed()
            });
            assert_eq!(found, expected, "{align:?} in a {line:?} line");
        }
    }
}

#[test]
fn a_child_of_a_grid_cell_is_placed_at_its_own_size_where_it_asks() {
    for (align, x, y) in [
        (Alignment::Start, 0., 0.),
        (Alignment::Center, 130., 40.),
        (Alignment::End, 260., 80.),
    ] {
        for uniform in [false, true] {
            let mut ui = TestApp::builder().size(300, 100).mount(move || {
                let child = small().h_align(align).v_align(align);
                if uniform {
                    uniform_grid((child,)).columns(1).rows(1).boxed()
                } else {
                    grid![child].boxed()
                }
            });
            ui.run_until_idle();
            let at = ui.by_text("A").bounds();
            assert_eq!(
                (at.x0, at.y0, at.width(), at.height()),
                (x, y, 40., 20.),
                "{align:?}, uniform {uniform}"
            );
        }
    }
}

#[test]
fn centered_is_the_width_up_to_a_maximum_in_the_middle() {
    for (window, expected) in [(480., (90., 390.)), (200., (0., 200.))] {
        for row in [false, true] {
            let mut ui = TestApp::builder().size(window, 100).mount(move || {
                if row {
                    // A builder's own method, and the one every view has.
                    col![row![text("A")].centered(300.)].boxed()
                } else {
                    col![col![text("A").fill_width()].boxed().centered(300.)].boxed()
                }
            });
            ui.run_until_idle();
            let bounds = ui.by_text("A").bounds();
            assert_eq!(bounds.x0, expected.0, "window {window}");
            if !row {
                assert_eq!(bounds.x1, expected.1, "window {window}");
            }
        }
    }
}
