use sagui::{headless::TestApp, prelude::*};
use sagui_site_demos::demos::split_bill;

#[test]
fn more_people_pay_less_each() {
    let mut ui = TestApp::builder().size(420, 270).mount(split_bill::view);
    ui.expect_text("30.80 each");

    ui.input("People").click();
    ui.press_key(Key::Up, Modifiers::empty());

    ui.expect_text("23.10 each");
    ui.expect_no_overflow();
    ui.assert_accessible();
}
