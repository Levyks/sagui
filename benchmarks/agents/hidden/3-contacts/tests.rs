mod common;
use common::*;
use sagui::headless::TestApp;
const SIZES: [(f64, f64); 2] = [(520., 420.), (1000., 700.)];
fn y(ui: &mut TestApp, name: &str) -> f64 { ui.cell(name).bounds().y0 }
fn sort(ui: &mut TestApp, name: &str) { ui.by_role(sagui::headless::Role::ColumnHeader).name(name).click(); ui.run_until_idle(); }
#[test] fn pictures() { shots(SIZES, |ui| { ui.input("Search").fill("ha"); ui.cell("Katherine Johnson").click(); }) }
#[test] fn sound_layout() { sound(SIZES, |ui| ui.input("Search").fill("zzz")) }
#[test] fn shows_all() { let ui = open(1000., 700.); for t in ["Contacts", "12 contacts", "Nobody selected", "Ada Lovelace", "Zürich"] { see(&ui, t) } }
#[test] fn searches_name_and_city() {
    let mut ui = open(1000., 700.);
    ui.input("Search").fill("HAMPTON"); ui.run_until_idle(); see(&ui, "2 contacts"); see(&ui, "Dorothy Vaughan"); no_see(&ui, "Ada Lovelace");
    ui.input("Search").fill("grace"); ui.run_until_idle(); see(&ui, "1 contact"); no_see(&ui, "1 contacts");
    ui.input("Search").fill("zzz"); ui.run_until_idle(); see(&ui, "No contacts match");
}
#[test] fn sorts_ages_as_numbers() {
    let mut ui = open(1000., 700.); sort(&mut ui, "Age");
    let (nine, thirty, hundred) = (y(&mut ui, "Margaret Hamilton"), y(&mut ui, "Ada Lovelace"), y(&mut ui, "Katherine Johnson"));
    assert!((nine < thirty && thirty < hundred) || (nine > thirty && thirty > hundred));
}
#[test] fn selects() { let mut ui = open(520., 420.); ui.cell("Ada Lovelace").click(); ui.run_until_idle(); see(&ui, "Selected: Ada Lovelace, London"); no_see(&ui, "Nobody selected"); }
#[test] fn last_row_is_reachable() { let mut ui = open(520., 420.); wheel_to(&mut ui, "Ada Lovelace", "Niklaus Wirth"); ui.cell("Niklaus Wirth").click(); ui.run_until_idle(); see(&ui, "Selected: Niklaus Wirth, Zürich"); see(&ui, "Contacts"); }
