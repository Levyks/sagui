//! Heights of the application's own are asked when the data changes, not on
//! every frame: a long table would be unusable.
#![cfg(feature = "headless")]
use sagui::{headless::TestApp, prelude::*};
use std::{cell::Cell, rc::Rc};

#[test]
fn scrolling_does_not_ask_the_height_of_every_row_again() {
    let asked = Rc::new(Cell::new(0));
    let seen = asked.clone();
    let tall = signal(false);
    let items = signal((0..500u32).collect::<Vec<_>>());
    let mut ui = TestApp::builder().size(300, 300).mount(move || {
        table(items, |i: &u32| *i)
            .columns([Column::computed("Name", |i: &u32| format!("R{i}"))])
            .row_heights(move |i: &u32| {
                seen.set(seen.get() + 1);
                if *i == 0 && tall.get_untracked() {
                    90.0
                } else {
                    30.0
                }
            })
    });
    let before = ui.row("R2").bounds().y0;
    asked.set(0);
    ui.wheel_at((150.0, 150.0).into(), 0.0, -1.0);
    ui.pump_frame();
    ui.wheel_at((150.0, 150.0).into(), 0.0, 1.0);
    ui.pump_frame();
    assert_eq!(asked.get(), 0);
    // A change of the data asks again.
    tall.set(true);
    items.update(|_| {});
    ui.pump_frame();
    assert_eq!(ui.row("R2").bounds().y0, before + 60.0);
}
