//! Measure and arrange give every view the same size.
#![cfg(feature = "headless")]

use sagui::core::geometry::BoxConstraints;
use sagui::core::id::NodeId;
use sagui::core::render::PaintCx;
use sagui::core::tree::{NodeFlags, TreeLayoutCx, UiTree, Widget};
use sagui::headless::TestApp;
use sagui::prelude::*;
use sagui::widgets::*;
use std::cell::RefCell;
use std::rc::Rc;

const EPS: f64 = 0.01;
const LONG: &str =
    "High at 04:12 and 16:35. Low at 10:20 and 22:41. The next spring tide is on Tuesday.";

/// What one node was measured with, what it answered, and where it ended up.
#[derive(Clone, Copy, Default)]
struct Seen {
    constraints: Option<BoxConstraints>,
    content: Size,
    bounds: Rect,
}
type Log = Rc<RefCell<Vec<Seen>>>;

/// A transparent wrapper (or, with no child, a block of text made of 10x10
/// cells) that writes down what layout tells it.
struct Probe {
    child: Option<AnyView>,
    cells: usize,
    log: Log,
    index: usize,
}
struct ProbeWidget {
    cells: usize,
    log: Log,
    index: usize,
}
impl View for Probe {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let child = self.child.map(|c| c.build(tree));
        tree.insert_widget(
            ProbeWidget {
                cells: self.cells,
                log: self.log,
                index: self.index,
            },
            child.into_iter().collect(),
        )
    }
}
impl Widget for ProbeWidget {
    fn measure(&mut self, cx: &mut TreeLayoutCx<'_>, c: &[NodeId], b: BoxConstraints) -> Size {
        let size = match c.first() {
            Some(&child) => cx.measure_child(child, b),
            None => {
                let across = ((b.max.width / 10.0).floor() as usize).clamp(1, self.cells);
                Size::new(
                    across as f64 * 10.0,
                    self.cells.div_ceil(across) as f64 * 10.0,
                )
            }
        };
        let seen = &mut self.log.borrow_mut()[self.index];
        seen.constraints = Some(b);
        // A block narrower than one cell cannot be helped.
        seen.content = b.constrain(size);
        size
    }
    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, c: &[NodeId], bounds: Rect) {
        self.log.borrow_mut()[self.index].bounds = bounds;
        if let Some(&child) = c.first() {
            cx.arrange_child(child, bounds);
        }
    }
    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}
}

/// xorshift: the cases are the same on every run.
struct Rng(u64);
impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
    fn length(&mut self) -> f64 {
        (self.below(60) * 10 + 10) as f64
    }
}

/// How a node was sized, for the failure report.
fn random_view(rng: &mut Rng, depth: u32, log: &Log, sizes: &mut Vec<String>) -> AnyView {
    let index = log.borrow().len();
    log.borrow_mut().push(Seen::default());
    sizes.push(String::new());
    let mut cells = 0;
    let mut kind = "text";
    let child = if depth >= 4 || (depth > 0 && rng.chance(25)) {
        cells = rng.below(40) as usize + 1;
        None
    } else {
        let count = rng.below(3) as usize + 1;
        let mut children = Vec::new();
        for _ in 0..count {
            children.push(random_view(rng, depth + 1, log, sizes));
        }
        let mut first = || children.pop().unwrap();
        let gap = rng.below(3) as f64 * 4.0;
        let padding = Insets::uniform(rng.below(3) as f64 * 6.0);
        Some(match rng.below(9) {
            0 => {
                kind = "column";
                vstack(children).gap(gap).padding(padding).boxed()
            }
            1 => {
                kind = "stretched column";
                vstack(children).stretch().padding(padding).boxed()
            }
            2 => {
                kind = "row";
                hstack(children).gap(gap).boxed()
            }
            3 => {
                kind = "stretched row";
                hstack(children).stretch().boxed()
            }
            4 => {
                kind = "card";
                card(first()).boxed()
            }
            5 => {
                kind = "layers";
                layers(children).boxed()
            }
            6 => {
                kind = "wrap panel";
                wrap_panel(children).gap(gap).boxed()
            }
            7 => {
                kind = "uniform grid";
                uniform_grid(children).columns(2usize).boxed()
            }
            _ => {
                kind = "show";
                show(true, first()).boxed()
            }
        })
    };
    let mut view = Probe {
        child,
        cells,
        log: log.clone(),
        index,
    }
    .boxed();
    let mut how = format!("#{index} {kind}");
    if cells > 0 {
        how += &format!(" of {cells} cells");
    }
    macro_rules! sometimes {
        ($percent:expr, $name:literal, $value:expr, |$v:ident| $apply:expr) => {
            if rng.chance($percent) {
                let $v = $value;
                how += &format!(" {}={:?}", $name, $v);
                view = $apply.boxed();
            }
        };
    }
    sometimes!(20, "width", rng.length(), |w| view.width(w));
    sometimes!(15, "height", rng.length(), |h| view.height(h));
    sometimes!(12, "min", (rng.length(), rng.length()), |s| view
        .min_size(s.0, s.1));
    sometimes!(12, "max", (rng.length(), rng.length()), |s| view
        .max_size(s.0, s.1));
    sometimes!(15, "margin", rng.below(4) as f64 * 5.0, |m| view
        .margin(Insets::uniform(m)));
    sometimes!(20, "flex", rng.below(3) as f64 + 1.0, |f| view.flex(f));
    let aligns = [
        Alignment::Start,
        Alignment::Center,
        Alignment::End,
        Alignment::Stretch,
    ];
    sometimes!(15, "h_align", aligns[rng.below(4) as usize], |a| view
        .h_align(a));
    sometimes!(15, "v_align", aligns[rng.below(4) as usize], |a| view
        .v_align(a));
    sizes[index] = how;
    view
}

fn disagreements(log: &Log, sizes: &[String]) -> Vec<String> {
    let mut wrong = Vec::new();
    for (index, seen) in log.borrow().iter().enumerate() {
        let Some(c) = seen.constraints else { continue };
        let got = seen.bounds.size();
        // Never laid out in more room than it was measured for, never in less
        // than it said it needs, and a fixed size is the same in both.
        let over = got.width > c.max.width + EPS || got.height > c.max.height + EPS;
        let cut = got.width + EPS < seen.content.width || got.height + EPS < seen.content.height;
        let fixed_w = sizes[index].contains(" width=") && (got.width - c.max.width).abs() > EPS;
        let fixed_h = sizes[index].contains(" height=") && (got.height - c.max.height).abs() > EPS;
        if over || cut || fixed_w || fixed_h {
            wrong.push(format!(
                "{}: measured {:?}..{:?} needing {:?}, arranged {:?}",
                sizes[index], c.min, c.max, seen.content, got
            ));
        }
    }
    wrong
}

#[test]
fn random_nestings_are_arranged_at_the_size_they_were_measured_at() {
    let mut failed = Vec::new();
    for seed in 1..=600_u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let window = (rng.length() + 100.0, rng.length() + 100.0);
        let log = Log::default();
        let sizes = Rc::new(RefCell::new(Vec::new()));
        let (l, s) = (log.clone(), sizes.clone());
        let _ui = TestApp::builder()
            .size(window.0, window.1)
            .mount(move || random_view(&mut rng, 0, &l, &mut s.borrow_mut()));
        let wrong = disagreements(&log, &sizes.borrow());
        if !wrong.is_empty() {
            failed.push(format!(
                "seed {seed}, window {window:?}:\n  {}\n  tree: {:?}",
                wrong.join("\n  "),
                sizes.borrow()
            ));
        }
    }
    assert!(
        failed.is_empty(),
        "{} cases disagree, the first:\n{}",
        failed.len(),
        failed[..failed.len().min(3)].join("\n")
    );
}

fn body() -> impl View {
    text(LONG).wrap().test_id("body")
}

/// The wrapped paragraph fits `width` and was given the height of its lines.
fn assert_wrapped(ui: &mut TestApp, width: f64, what: &str) {
    let b = ui.by_test_id("body").bounds();
    assert!(b.width() <= width + EPS, "{what}: {b:?}");
    assert_eq!(ui.performance_stats().overflow_count, 0, "{what}: overflow");
    // As tall as the same paragraph given that width outright.
    let wide = b.width();
    let needed = TestApp::builder()
        .size(900, 600)
        .mount(move || col![body().width(wide)])
        .by_test_id("body")
        .bounds()
        .height();
    let one = TestApp::builder()
        .size(900, 600)
        .mount(|| col![body()])
        .by_test_id("body")
        .bounds()
        .height();
    assert!(needed > one, "{what}: not wrapped, {b:?}");
    assert!(b.height() + EPS >= needed, "{what}: cut, {b:?} of {needed}");
}

#[test]
fn a_fixed_or_maximum_width_wins_over_the_parents_minimum() {
    type Build = fn() -> AnyView;
    let cases: [(&str, f64, Build); 9] = [
        ("root width", 300.0, || col![body()].width(300.0).boxed()),
        ("root width and padding", 300.0, || {
            col![body()].padding(24).width(300.0).boxed()
        }),
        ("root max_size", 300.0, || {
            col![body()].max_size(300.0, 900.0).boxed()
        }),
        ("root width and margin", 300.0, || {
            col![body()].width(300.0).margin(20).boxed()
        }),
        ("flexed with max", 300.0, || {
            row![col![body()].max_size(300.0, 900.0).flex(1)].boxed()
        }),
        ("card passing the minimum on", 300.0, || {
            card(col![body()].width(300.0)).boxed()
        }),
        ("show passing it on", 300.0, || {
            show(true, col![body()].width(300.0)).boxed()
        }),
        ("stretched", 300.0, || {
            col![col![body()].width(300.0)].stretch().boxed()
        }),
        ("grid cell", 300.0, || {
            grid![col![body()].max_size(300.0, 900.0)].boxed()
        }),
    ];
    for (what, width, build) in cases {
        let mut ui = TestApp::builder().size(900, 600).mount(build);
        assert_wrapped(&mut ui, width, what);
    }
}

#[test]
fn a_width_larger_than_the_room_is_measured_at_the_room() {
    type Build = fn() -> AnyView;
    let cases: [(&str, Build); 4] = [
        ("fixed card", || col![card(body()).width(412.0)].boxed()),
        ("max card", || {
            col![card(body()).max_size(412.0, 900.0)].boxed()
        }),
        ("min card", || {
            col![card(body()).min_size(412.0, 0.0)].boxed()
        }),
        ("fixed card with margin", || {
            col![card(body()).width(412.0).margin(10)].boxed()
        }),
    ];
    for (what, build) in cases {
        let mut ui = TestApp::builder().size(300, 600).mount(build);
        assert_wrapped(&mut ui, 300.0, what);
    }
}

#[test]
fn a_popup_as_wide_as_its_anchor_keeps_a_fixed_width_inside() {
    let open = signal(true);
    let mut ui = TestApp::builder().size(900, 600).mount(move || {
        popup(open, button("Anchor").width(600.0), || {
            col![body()].width(200.0)
        })
    });
    assert_wrapped(&mut ui, 200.0, "popup");
}

#[test]
fn content_too_tall_for_a_fixed_height_is_reported() {
    let ui = TestApp::builder().size(300, 200).mount(|| {
        col![
            col![text("a"), text("b")].height(500.0),
            text("c").height(20.0)
        ]
        .height(600.0)
    });
    assert!(ui.performance_stats().overflow_count > 0);
}
