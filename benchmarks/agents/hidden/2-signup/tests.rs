mod common;
use common::*;
use sagui::core::event::Key;
use sagui::headless::TestApp;
const SIZES: [(f64, f64); 2] = [(360., 560.), (800., 700.)];
fn submit(ui: &mut TestApp) { if ui.semantics().iter().any(|n| n.name() == "Create account" && n.node.role() == sagui::headless::Role::Button && !n.node.is_disabled()) { ui.button("Create account").click(); ui.run_until_idle(); } }
fn fill(ui: &mut TestApp, email: &str, password: &str) { ui.input("Email").fill(email); ui.input("Password").fill(password); }
#[test] fn pictures() { shots(SIZES, |ui| { fill(ui, "ada", "short"); submit(ui); }) }
#[test] fn sound_layout() { sound(SIZES, |ui| { fill(ui, "ada", "short"); submit(ui); }) }
#[test] fn quiet_at_first() { let ui = open(360., 560.); see(&ui, "Create your account"); no_see(&ui, "Enter a valid email"); no_see(&ui, "Use at least 8 characters"); }
#[test] fn says_what_is_wrong() {
    let mut ui = open(360., 560.);
    fill(&mut ui, "ada", "short"); key(&mut ui, Key::Tab);
    ui.expect_text("Enter a valid email"); ui.expect_text("Use at least 8 characters");
}
#[test] fn needs_country_and_terms() {
    let mut ui = open(360., 560.);
    fill(&mut ui, "ada@example.com", "longenough"); submit(&mut ui); no_see(&ui, "Welcome");
    ui.select("Country").choose("Japan"); submit(&mut ui); no_see(&ui, "Welcome");
    ui.checkbox("I accept the terms").click(); submit(&mut ui); see(&ui, "Welcome, ada@example.com"); no_see(&ui, "Create your account");
}
#[test] fn enter_submits() {
    let mut ui = open(360., 560.);
    ui.input("Email").fill("ada@example.com"); ui.select("Country").choose("Brazil"); ui.checkbox("I accept the terms").click();
    ui.input("Password").fill("longenough"); key(&mut ui, Key::Enter); see(&ui, "Welcome, ada@example.com");
}
