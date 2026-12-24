mod common;
use common::*;
use sagui::core::event::Key;
use sagui::headless::TestApp;
const SIZES: [(f64, f64); 2] = [(360., 420.), (800., 700.)];
fn add(ui: &mut TestApp, name: &str) { ui.input("New task").fill(name); ui.button("Add").click(); ui.run_until_idle(); }
fn three(ui: &mut TestApp) { for t in ["Milk", "Call the electrician about the broken lamp in the kitchen", "Rent"] { add(ui, t) } ui.checkbox("Rent").click(); ui.run_until_idle(); }
#[test] fn pictures() { shots(SIZES, three) }
#[test] fn sound_layout() { sound(SIZES, three) }
#[test] fn empty() { let mut ui = open(360., 420.); see(&ui, "Nothing to do"); ui.button("Clear done").expect_disabled(); add(&mut ui, "  "); see(&ui, "Nothing to do"); see(&ui, "0 left"); }
#[test] fn adds() {
    let mut ui = open(360., 420.); add(&mut ui, "Milk"); ui.input("New task").expect_value(""); see(&ui, "1 left"); no_see(&ui, "Nothing to do");
    ui.input("New task").fill("Rent"); key(&mut ui, Key::Enter); ui.checkbox("Rent").expect_unchecked(); see(&ui, "2 left"); ui.input("New task").expect_value("");
}
#[test] fn checks_filters_clears() {
    let mut ui = open(800., 700.); three(&mut ui); see(&ui, "2 left"); ui.button("Clear done").expect_enabled();
    choose(&mut ui, "Active"); no_see(&ui, "Rent"); see(&ui, "Milk");
    choose(&mut ui, "Done"); see(&ui, "Rent"); no_see(&ui, "Milk");
    ui.button("Clear done").click(); ui.run_until_idle(); see(&ui, "Nothing to do"); ui.button("Clear done").expect_disabled();
    choose(&mut ui, "All"); see(&ui, "Milk"); no_see(&ui, "Rent");
}
#[test] fn deletes() { let mut ui = open(360., 420.); three(&mut ui); ui.button("Delete Milk").click(); ui.run_until_idle(); no_see(&ui, "Milk"); see(&ui, "1 left"); }
#[test] fn many_scroll() {
    let mut ui = open(360., 420.); for i in 1..=30 { add(&mut ui, &format!("Task {i:02}")) }
    ui.expect_no_overflow(); ui.checkbox("Task 30").scroll_into_view(); ui.checkbox("Task 30").click(); ui.run_until_idle(); see(&ui, "29 left");
    for b in ["Add", "Clear done"] { let r = ui.button(b).bounds(); assert!(r.y0 >= 0. && r.y1 <= 420., "{b} {r:?}") }
}
