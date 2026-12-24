//! `responsive` and `breakpoints`: layout from the width the parent offers.
#![cfg(feature = "headless")]
use sagui::core::tree::{NodeFlags, TreeLayoutCx, UiTree, Widget};
use sagui::core::{geometry::BoxConstraints, render::PaintCx};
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

/// Whether the last painted frame shows `text`. Unlike queries, renders nothing new.
fn painted(ui: &TestApp, text: &str) -> bool {
    ui.drawn_texts().contains(&text)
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
    assert!(painted(&ui, "w=500 h=inf"));
    ui.resize(420, 300);
    assert!(painted(&ui, "w=420 h=inf"));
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
    type Case = (&'static str, fn() -> AnyView);
    let cases: [Case; 6] = [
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
            // Everything settles within the first frame.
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

/// Counts layout passes: a tree arranges every node once in each.
#[derive(Clone, Default)]
struct Passes(
    Rc<Cell<u32>>,
    /// When set, every pass changes it and asks for another pass.
    Option<Signal<u32>>,
);
impl Passes {
    fn take(&self) -> u32 {
        self.0.replace(0)
    }
}
impl View for Passes {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(self, Default::default())
    }
}
impl Widget for Passes {
    fn measure(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], _: BoxConstraints) -> Size {
        Size::ZERO
    }
    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, _: &[NodeId], _: Rect) {
        self.0.set(self.0.get() + 1);
        if let Some(changes) = self.1 {
            changes.update(|n| *n += 1);
            cx.request_second_pass();
        }
    }
    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}
}

#[test]
fn breakpoints_are_right_on_the_first_frame_and_on_the_crossing_frame() {
    let passes = Passes::default();
    let builds = Builds::default();
    let (probe, view) = (passes.clone(), builds.clone());
    let mut ui = app(599, move || col![probe, two_bands(view)]);
    assert!(painted(&ui, "narrow"));
    assert_eq!(passes.take(), 1);
    // `resize` renders exactly one frame.
    ui.resize(600, 300);
    assert!(painted(&ui, "wide") && !painted(&ui, "narrow"));
    assert_eq!(passes.take(), 2);
    ui.resize(700, 300);
    assert_eq!(passes.take(), 1);
    assert_eq!((builds.0.get(), builds.1.get()), (1, 1));
    settled(&mut ui);
}

#[test]
fn a_splitter_pane_builds_only_the_band_it_shows() {
    let builds = Builds::default();
    let view = builds.clone();
    let ui = &mut app(1000, move || {
        hsplitter(signal(0.5), two_bands(view), text("side"))
    });
    assert!(painted(ui, "narrow"));
    assert_eq!((builds.0.get(), builds.1.get()), (1, 0));
}

#[test]
fn an_unlimited_width_shows_the_widest_view_on_the_first_frame() {
    let builds = Builds::default();
    let view = builds.clone();
    let mut ui = app(500, move || row![two_bands(view), text("after")]);
    assert!(painted(&ui, "wide"));
    assert_eq!((builds.0.get(), builds.1.get()), (0, 1));
    // The row made room for it in the same frame.
    let wide = ui.by_text("wide").bounds();
    ui.by_text("after").expect_right_of(wide);
}

#[test]
fn responsive_content_is_right_on_the_first_frame_and_after_a_resize() {
    let passes = Passes::default();
    let probe = passes.clone();
    let mut ui = app(1000, move || {
        col![
            probe,
            hsplitter(signal(0.5), responsive(label_for), text("side"))
                .bar_thickness(6.0)
                .frame_height(100),
        ]
    });
    assert!(painted(&ui, "w=497 h=100"), "{:?}", ui.drawn_texts());
    assert_eq!(passes.take(), 2);
    ui.resize(800, 300);
    assert!(painted(&ui, "w=397 h=100"), "{:?}", ui.drawn_texts());
    assert_eq!(passes.take(), 2);
    settled(&mut ui);
}

#[test]
fn a_size_nobody_reads_costs_no_second_pass() {
    let passes = Passes::default();
    let probe = passes.clone();
    let mut ui = app(500, move || col![probe, responsive(|_| text("fixed"))]);
    ui.resize(400, 300);
    passes.take();
    ui.resize(450, 300);
    assert_eq!(passes.take(), 1);
}

#[test]
fn a_request_from_the_second_pass_waits_for_the_next_frame() {
    let changes = signal(0);
    let passes = Passes(Default::default(), Some(changes));
    let probe = passes.clone();
    let mut ui = app(500, move || {
        col![probe, text(move || format!("{}", changes.get()))]
    });
    assert_eq!(passes.take(), 2);
    for _ in 0..3 {
        ui.pump_frame();
        assert_eq!(passes.take(), 2);
    }
}

#[test]
fn the_state_keeping_example_in_the_layout_contract() {
    let ui = app(800, || {
        responsive(|size| {
            either(
                move || size.get().width >= 600.,
                text("wide"),
                text("narrow"),
            )
        })
    });
    assert!(painted(&ui, "wide"));
}
