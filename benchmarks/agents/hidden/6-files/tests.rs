mod common;
use common::*;
use sagui::core::event::Key;
use sagui::headless::TestApp;
const SIZES: [(f64, f64); 2] = [(560., 420.), (1000., 700.)];
fn pick(ui: &mut TestApp, name: &str) { ui.tree_item(name).click(); ui.run_until_idle(); }
fn expand(ui: &mut TestApp, name: &str) { ui.tree_item(name).expand(); ui.run_until_idle(); }
fn long(ui: &mut TestApp) { expand(ui, "docs"); pick(ui, "release-notes-and-migration-guide.md"); }
#[test] fn pictures() { shots(SIZES, long) }
#[test] fn sound_layout() { sound(SIZES, long) }
#[test] fn first_look() { let ui = open(560., 420.); for t in ["project", "src", "README.md", "Select a file"] { see(&ui, t) } no_see(&ui, "main.rs"); }
#[test] fn file_details() { let mut ui = open(1000., 700.); expand(&mut ui, "src"); pick(&mut ui, "main.rs"); see(&ui, "project/src/main.rs"); see(&ui, "4 KB"); no_see(&ui, "Select a file"); }
#[test] fn folder_details() { let mut ui = open(1000., 700.); pick(&mut ui, "src"); see(&ui, "project/src"); see(&ui, "3 items"); }
#[test] fn finds() {
    let mut ui = open(1000., 700.); ui.input("Find file").fill("slider"); ui.run_until_idle(); for t in ["project", "src", "widgets", "slider.rs"] { see(&ui, t) } no_see(&ui, "README.md");
    pick(&mut ui, "slider.rs"); see(&ui, "project/src/widgets/slider.rs"); ui.input("Find file").fill(""); ui.run_until_idle(); see(&ui, "README.md"); }
#[test] fn divider_moves() {
    // Either way: a page may well limit how narrow or wide a side can get.
    let mut ui = open(1000., 700.); let before = ui.input("Find file").bounds().x1;
    let mut x = before; while x < before + 60. {
        for by in [-100., 100.] { ui.drag(sagui::prelude::Point::new(x, 500.), sagui::prelude::Point::new(x + by, 500.)); if (ui.input("Find file").bounds().x1 - before).abs() > 20. { return } }
        x += 1.;
    }
    let _ = Key::Tab; panic!("no divider found");
}
