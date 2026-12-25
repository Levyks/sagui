//! The steps that do not fit are in a menu, as they are in the trail.
#![cfg(feature = "headless")]
use sagui::widgets::{breadcrumbs, crumb};
use sagui::{core::accesskit::Role, headless::TestApp, prelude::*};
use std::{cell::Cell, rc::Rc};

#[test]
fn a_disabled_step_stays_disabled_in_the_menu() {
    let pressed = Rc::new(Cell::new(0));
    let seen = pressed.clone();
    let mut ui = TestApp::builder().size(260, 300).mount(move || {
        breadcrumbs(vec![
            crumb("Home"),
            crumb("Customers of the north region")
                .on_click(move || seen.set(seen.get() + 1))
                .enabled(false),
            crumb("Orders of this year").on_click(|| {}),
            crumb("Order 1234"),
        ])
    });
    ui.by_role(Role::Button).name("More").click();
    let at = ui
        .by_role(Role::MenuItem)
        .name("Customers of the north region")
        .bounds()
        .center();
    ui.click_at(at);
    assert_eq!(pressed.get(), 0);
}
