//! A grid keeps the first item in view when its columns change.
#![cfg(feature = "headless")]
use sagui::{headless::TestApp, prelude::*};

#[test]
fn the_first_item_stays_when_the_columns_change() {
    let handle = scroll_handle();
    let scrolled = handle;
    let mut ui = TestApp::builder().size(420., 300.).mount(move || {
        virtual_grid(1000usize, 100., 40., |i| button(format!("Cell {i}")))
            .gap(0.)
            .key(|i| *i)
            .scroll_handle(scrolled)
    });
    handle.scroll_to_key(152usize);
    ui.pump_frame();
    // The first cell whose button is in view.
    let first = |ui: &mut TestApp| {
        ui.accessibility_tree()
            .nodes
            .iter()
            .filter(|(_, n)| n.bounds().is_some_and(|b| b.y1 > 0.5 && b.y0 < 300.))
            .filter_map(|(_, n)| n.label()?.strip_prefix("Cell ")?.parse::<usize>().ok())
            .min()
            .unwrap()
    };
    let mut top = first(&mut ui);
    for width in [220., 620., 420.] {
        ui.resize(width, 300.);
        ui.pump_frame();
        let now = first(&mut ui);
        let lanes = (width / 100.) as usize;
        assert!(now <= top && top < now + lanes, "{width}: {now} of {top}");
        top = now;
    }
}
