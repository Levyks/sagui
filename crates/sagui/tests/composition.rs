#![cfg(feature = "headless")]
use sagui::{headless::TestHarness, prelude::*};

#[test]
fn order_and_composition() {
    let fired = signal(false);
    let a: sagui::widgets::Button = button("A")
        .margin(4)
        .width(100)
        .on_click(move || fired.set(true));
    let b: sagui::widgets::Button = button("B").on_click(|| {}).width(100).margin(4);
    let ui = TestHarness::new(
        col![
            a,
            b,
            None::<sagui::widgets::Button>,
            (),
            row![],
            stack![text("XY")],
            grid![text("G").grid_cell(0, 0)],
            dock![text("D")],
        ]
        .gap(2),
    );
    assert_eq!(ui.drawn_texts(), ["A", "B", "XY", "G", "D"]);
    assert_eq!(ui.performance_stats().overflow_count, 0);
}

#[test]
fn branch_lifetimes() {
    let open = signal(true);
    let n = signal(0);
    let mut ui = TestHarness::new(col![
        show(open, text("persistent")),
        when(open, move || {
            n.update(|x| *x += 1);
            text("conditional")
        }),
        switch(open, |on| if *on {
            button("on").boxed()
        } else {
            text("off").boxed()
        }),
    ]);
    assert_eq!(ui.drawn_texts(), ["persistent", "conditional", "on"]);
    open.set(false);
    ui.pump_frame();
    assert_eq!(ui.drawn_texts(), ["off"]);
    open.set(true);
    ui.pump_frame();
    assert_eq!(n.get(), 2);
}

#[test]
fn long_heterogeneous_child_lists() {
    macro_rules! long {
        ($name:ident) => {
            $name![
                text("1"),
                button("2"),
                text("3"),
                text("4"),
                text("5"),
                text("6"),
                text("7"),
                text("8"),
                text("1"),
                button("2"),
                text("3"),
                text("4"),
                text("5"),
                text("6"),
                text("7"),
                text("8"),
                text("1"),
                button("2"),
                text("3"),
                text("4"),
                text("5"),
                text("6"),
                text("7"),
                text("8"),
                text("1"),
                button("2"),
                text("3"),
                text("4"),
                text("5"),
                text("6"),
                text("7"),
                text("8"),
                text("33"),
            ]
        };
    }
    for view in [long!(col).boxed(), long!(dock).boxed(), long!(grid).boxed()] {
        assert_eq!(TestHarness::new(view).drawn_texts().len(), 33);
    }
}
