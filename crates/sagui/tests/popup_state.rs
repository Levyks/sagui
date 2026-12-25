//! Where the state of a popup opened from a handler lives.
#![cfg(feature = "headless")]

use sagui::headless::TestApp;
use sagui::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

type Made = Rc<RefCell<Vec<RwSignal<u32>>>>;

fn counter(made: &Made) -> impl View + use<> {
    let count = signal(0);
    made.borrow_mut().push(count);
    text(move || format!("Count {}", count.get()))
}

#[test]
fn state_made_in_a_scoped_view_goes_with_the_popup() {
    let made = Made::default();
    let seen = made.clone();
    let mut ui = TestApp::new(col![button("Open").on_click_with(move |cx| {
        let seen = seen.clone();
        cx.popup(scoped_view(move |_| counter(&seen))).open();
    })]);
    for _ in 0..3 {
        ui.button("Open").click();
        ui.expect_text("Count 0");
        assert!(made.borrow().last().is_some_and(|count| count.is_alive()));
        ui.press_key(Key::Escape, Default::default());
        ui.by_text("Count 0").expect_count(0);
    }
    assert_eq!(made.borrow().len(), 3);
    assert!(made.borrow().iter().all(|count| !count.is_alive()));
}
