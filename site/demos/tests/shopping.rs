use sagui::{
    core::accesskit::Role,
    headless::{TestApp, TestHarness},
    prelude::*,
};
use sagui_site_demos::{demos::phone_shopping, theme};

fn phone() -> TestHarness {
    TestApp::builder()
        .size(390, 700)
        .theme(theme(false, false, 0, -1.0, 2))
        .mount(phone_shopping::view)
}

#[test]
fn a_recipe_adds_what_it_needs() {
    let mut ui = phone();
    ui.expect_text("4 to buy");
    ui.by_text("Recipes").click();
    ui.button("Moqueca").click();
    ui.button("Add all to the list").click();
    ui.by_text("List").click();
    ui.expect_text("9 to buy");
    ui.checkbox("Coconut milk").check();
    ui.expect_text("8 to buy");
}

#[test]
fn the_sheet_adds_one_thing() {
    let mut ui = phone();
    ui.button("Add").click();
    ui.input("What").click();
    ui.type_text("Limes");
    ui.press_key(Key::Enter, Modifiers::empty());
    ui.checkbox("Limes").expect_unchecked();
    ui.expect_text("5 to buy");
}

#[test]
fn a_row_is_deleted_from_its_menu_and_comes_back() {
    let mut ui = phone();
    let at = ui.checkbox("Rice").center();
    ui.right_click_at(at);
    ui.by_role(Role::MenuItem).name("Delete").click();
    ui.expect_text("3 to buy");
    ui.button("Undo").click();
    ui.expect_text("4 to buy");
}
