//! `responsive` and `breakpoints`: layout from the width the parent offers.
#![cfg(feature = "headless")]
use sagui::headless::TestApp;
use sagui::prelude::*;
use sagui::widgets::GridLength;
use std::cell::Cell;
use std::rc::Rc;

fn app<V: View + 'static>(width: u32, f: impl FnOnce() -> V + 'static) -> TestApp {
    TestApp::builder().size(width, 300).mount(f)
}

fn label_for(size: Memo<Size>) -> impl View {
    text(move || format!("w={} h={}", size.get().width, size.get().height))
}

#[derive(Clone, Default)]
struct Builds(Rc<Cell<u32>>, Rc<Cell<u32>>);

fn two_bands(builds: Builds) -> impl View {
    let Builds(narrow, wide) = builds;
    breakpoints(move || {
        narrow.set(narrow.get() + 1);
        text("narrow")
    })
    .at(600., move || {
        wide.set(wide.get() + 1);
        text("wide")
    })
}

fn settled(ui: &mut TestApp) {
    ui.run_until_idle();
    let frames = ui.frames_rendered();
    for _ in 0..5 {
        ui.pump_frame();
    }
    assert_eq!(ui.frames_rendered(), frames, "redraws while idle");
}

#[test]
fn the_builder_runs_once_and_sees_the_offered_size() {
    let builds = Rc::new(Cell::new(0));
    let count = builds.clone();
    let mut ui = app(500, move || {
        col![responsive(move |size| {
            count.set(count.get() + 1);
            label_for(size)
        })]
    });
    // Right on the first frame: no settling needed.
    ui.expect_text("w=500 h=inf");
    ui.resize(420, 300);
    settled(&mut ui);
    ui.expect_text("w=420 h=inf");
    assert_eq!(builds.get(), 1);
}

#[test]
fn switches_at_the_breakpoint_only() {
    let builds = Builds::default();
    let view = builds.clone();
    let mut ui = app(599, move || two_bands(view));
    ui.expect_text("narrow");
    for (width, name) in [
        (600, "wide"),
        (601, "wide"),
        (900, "wide"),
        (599, "narrow"),
        (1, "narrow"),
    ] {
        ui.resize(width, 300);
        settled(&mut ui);
        ui.expect_text(name);
    }
    assert_eq!((builds.0.get(), builds.1.get()), (2, 1));
}

#[test]
fn order_of_at_calls_does_not_matter() {
    let mut ui = app(700, || {
        breakpoints(|| text("s"))
            .at(900., || text("l"))
            .at(600., || text("m"))
    });
    ui.expect_text("m");
    ui.resize(900, 300);
    ui.run_until_idle();
    ui.expect_text("l");
}

#[test]
fn a_splitter_drag_rebuilds_only_when_crossing() {
    let builds = Builds::default();
    let view = builds.clone();
    let ratio = signal(0.5);
    let mut ui = app(1000, move || {
        hsplitter(ratio, two_bands(view), text("side"))
    });
    settled(&mut ui);
    ui.expect_text("narrow");
    let start = builds.0.get() + builds.1.get();
    let mut x = 500.;
    for to in [520., 560., 590., 640., 700., 660., 620.] {
        ui.drag(Point::new(x, 150.), Point::new(to, 150.));
        x = to;
        settled(&mut ui);
    }
    ui.expect_text("wide");
    assert_eq!(builds.0.get() + builds.1.get(), start + 1);
    ui.drag(Point::new(x, 150.), Point::new(400., 150.));
    settled(&mut ui);
    ui.expect_text("narrow");
}

#[test]
fn unbounded_width_is_infinite_and_flex_bounds_it() {
    let mut ui = app(500, || row![responsive(label_for)]);
    settled(&mut ui);
    ui.expect_text("w=inf h=300");
    let mut ui = app(500, || {
        row![text("side").frame_width(100), responsive(label_for).flex(1)]
            .gap(0)
            .fill_width()
    });
    settled(&mut ui);
    ui.expect_text("w=400 h=300");
}

#[test]
fn inside_a_scroll_the_scrolling_axis_is_unbounded() {
    let mut ui = app(500, || scroll(col![responsive(label_for)]));
    settled(&mut ui);
    ui.expect_text("w=500 h=inf");
    let mut ui = app(500, || scroll(responsive(label_for)).horizontal());
    settled(&mut ui);
    ui.expect_text("w=inf h=300");
    let mut ui = app(500, || scroll(responsive(label_for)).both_axes());
    settled(&mut ui);
    ui.expect_text("w=inf h=inf");
}

/// Each band is as wide as the other band would want: the worst case for a loop.
fn contrary() -> impl View {
    breakpoints(|| text("narrow band, wide content").frame_width(700))
        .at(600., || text("wide band").frame_width(50))
}

#[test]
fn content_that_depends_on_the_band_does_not_loop() {
    let cases: [(&str, fn() -> AnyView); 6] = [
        ("root", || contrary().boxed()),
        ("column", || {
            col![contrary()].align(Alignment::Start).boxed()
        }),
        ("row", || row![contrary()].boxed()),
        ("auto column", || {
            grid![contrary().grid_cell(0, 0), text("x").grid_cell(0, 1)]
                .columns([GridLength::Auto, GridLength::Auto])
                .boxed()
        }),
        ("auto pane", || {
            hsplitter_lengths(
                signal(GridLength::Auto),
                signal(GridLength::Star(1.)),
                contrary(),
                text("x"),
            )
            .boxed()
        }),
        ("scroll", || scroll(contrary()).both_axes().boxed()),
    ];
    for (name, view) in cases {
        for width in [300, 800] {
            let mut ui = app(width, view);
            // One extra pass at most.
            ui.pump_frame();
            let frames = ui.frames_rendered();
            ui.pump_frame();
            ui.pump_frame();
            assert_eq!(ui.frames_rendered(), frames, "{name} at {width}");
        }
    }
}

#[test]
fn an_auto_grid_column_offers_no_limit_of_its_own() {
    let mut ui = app(800, || {
        grid![responsive(label_for).grid_cell(0, 0)].columns([GridLength::Auto])
    });
    settled(&mut ui);
    ui.expect_text("w=inf h=300");
}

#[test]
fn either_keeps_state_and_breakpoints_rebuild_it() {
    fn counter(name: &'static str) -> impl View {
        let n = signal(0);
        button(move || format!("{name} {}", n.get())).on_click(move || n.update(|n| *n += 1))
    }
    let mut ui = app(800, || {
        col![
            responsive(|size| {
                let wide = move || size.get().width >= 600.;
                either(wide, counter("kept wide"), counter("kept narrow"))
            }),
            breakpoints(|| counter("small")).at(600., || counter("large")),
        ]
    });
    ui.button("kept wide 0").click();
    ui.button("large 0").click();
    for width in [400, 800] {
        ui.resize(width, 300);
        ui.run_until_idle();
    }
    ui.expect_text("kept wide 1");
    ui.expect_text("large 0");
}

#[test]
fn the_examples_in_the_layout_contract() {
    fn list() -> impl View {
        text("list")
    }
    fn detail() -> impl View {
        text("detail")
    }
    let mut ui = app(800, || {
        col![
            breakpoints(|| col![list(), detail()])
                .at(700., || row![list().flex(1), detail().flex(2)]),
            responsive(move |size| text(move || format!("{:.0} DIP", size.get().width))),
        ]
    });
    settled(&mut ui);
    ui.expect_text("800 DIP");
    let list = ui.by_text("list").bounds();
    ui.by_text("detail").expect_right_of(list);
}
