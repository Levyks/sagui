use sagui::{
    core::event::Event,
    headless::{TestApp, TestHarness},
    prelude::*,
};
use sagui_site_demos::demos::workspace;

fn studio() -> TestHarness {
    TestApp::builder().size(1180, 640).mount(workspace::view)
}

const CTRL: Modifiers = Modifiers::CTRL;

#[test]
fn a_mistake_is_listed_and_leads_to_its_line() {
    let mut ui = studio();
    ui.input("flower.turtle").click();
    ui.press_key(Key::End, CTRL);
    ui.type_text("jump 3");
    assert!(ui.drawn_texts().contains(&"flower.turtle •"));

    let problem = "Line 30: “jump” is not something the turtle knows";
    ui.press_key(Key::Home, CTRL);
    ui.expect_text("Line 1, column 1");
    ui.button(problem).click();
    ui.expect_text("Line 30, column 7");

    // Undo takes the mistake and its message away.
    ui.button("Undo").click();
    ui.button(problem).expect_count(0);
    ui.assert_accessible();
}

#[test]
fn saving_clears_the_mark() {
    let mut ui = studio();
    ui.button("Save").expect_disabled();
    ui.input("flower.turtle").click();
    ui.type_text("# mine ");
    assert!(ui.drawn_texts().contains(&"flower.turtle •"));
    ui.press_key(Key::Char('s'), CTRL);
    assert!(!ui.drawn_texts().iter().any(|t| t.contains('•')), "{:?}", ui.drawn_texts());
}

#[test]
fn a_new_drawing_opens_and_draws() {
    let mut ui = studio();
    ui.button("New drawing").click();
    ui.input("Name").click();
    ui.type_text("kite");
    ui.press_key(Key::Enter, Modifiers::empty());
    ui.expect_text("4 lines");
    ui.input("kite.turtle").click();
    ui.press_key(Key::Char('a'), CTRL);
    ui.type_text("repeat 3 { forward 9 right 120 }");
    ui.expect_text("3 lines");
}

#[test]
fn it_fits_a_phone() {
    let mut ui = TestApp::builder().size(350, 600).mount(workspace::view);
    ui.input("flower.turtle").expect_visible();
    ui.expect_no_overflow();
}

#[test]
fn it_indents_as_an_editor_does() {
    let mut ui = studio();
    ui.button("New drawing").click();
    ui.type_text("kite");
    ui.press_key(Key::Enter, Modifiers::empty());
    ui.input("kite.turtle").click();
    ui.press_key(Key::Char('a'), CTRL);
    ui.type_text("repeat 2 {");
    ui.press_key(Key::Enter, Modifiers::empty());
    ui.type_text("forward 9");
    ui.expect_text("Line 2, column 14");
    ui.press_key(Key::Tab, Modifiers::empty());
    ui.input("kite.turtle").expect_focused();
}

#[test]
fn a_middle_click_closes_a_tab() {
    let mut ui = studio();
    let at = ui.by_role(sagui::core::accesskit::Role::Tab).name("tree.turtle").center();
    let (button, modifiers) = (MouseButton::Middle, Modifiers::empty());
    ui.dispatch(Event::PointerDown { pos: at, button, click_count: 1, modifiers });
    ui.dispatch(Event::PointerUp { pos: at, button, modifiers });
    ui.by_role(sagui::core::accesskit::Role::Tab).name("tree.turtle").expect_count(0);
    // The tab that was open still is.
    ui.input("flower.turtle").expect_visible();
}
