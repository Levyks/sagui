mod common;
use common::*;
use sagui::headless::Role;
use sagui::headless::TestApp;
const SIZES: [(f64, f64); 2] = [(480., 520.), (900., 700.)];
fn flip(ui: &mut TestApp, name: &str) { ui.by_role(Role::Switch).name(name).click(); ui.run_until_idle(); }
#[test] fn pictures() { shots(SIZES, |ui| { flip(ui, "Reduce motion"); choose(ui, "Dark"); }) }
#[test] fn sound_layout() { sound(SIZES, |ui| flip(ui, "Email notifications")) }
#[test] fn starts_clean() {
    let mut ui = open(480., 520.);
    ui.button("Save").expect_disabled(); ui.button("Discard").expect_disabled();
    for t in ["Settings", "Appearance", "Notifications"] { see(&ui, t) }
    no_see(&ui, "Saved");
}
#[test] fn save_and_discard() {
    let mut ui = open(480., 520.);
    flip(&mut ui, "Reduce motion");
    ui.button("Save").expect_enabled(); ui.button("Discard").expect_enabled();
    ui.button("Save").click(); ui.run_until_idle();
    see(&ui, "Saved"); ui.button("Save").expect_disabled();
    flip(&mut ui, "Email notifications"); no_see(&ui, "Saved");
    ui.button("Discard").click(); ui.run_until_idle();
    ui.by_role(Role::Switch).name("Email notifications").expect_checked();
    ui.by_role(Role::Switch).name("Reduce motion").expect_checked();
    ui.button("Discard").expect_disabled();
}
#[test] fn undoing_by_hand_is_clean() {
    let mut ui = open(480., 520.);
    choose(&mut ui, "Dark"); ui.button("Save").expect_enabled();
    choose(&mut ui, "System"); ui.button("Save").expect_disabled();
}
#[test] fn digest_follows_email() {
    let mut ui = open(480., 520.);
    ui.input("Digest every (hours)").expect_enabled(); ui.input("Digest every (hours)").expect_value("8");
    flip(&mut ui, "Email notifications");
    ui.input("Digest every (hours)").expect_disabled();
}
