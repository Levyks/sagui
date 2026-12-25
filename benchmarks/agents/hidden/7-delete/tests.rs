mod common;
use common::*;
use sagui::core::event::Key;
use sagui::headless::TestApp;
const SIZES: [(f64, f64); 2] = [(400., 420.), (800., 600.)];
fn ask(ui: &mut TestApp, name: &str) { ui.by_text(name).click(); ui.run_until_idle(); ui.button("Delete").click(); ui.run_until_idle(); }
fn remove(ui: &mut TestApp, name: &str) { ask(ui, name); ui.button("Delete project").click(); ui.advance_time(std::time::Duration::from_millis(400)); }
fn has(ui: &TestApp, name: &str) -> bool { ui.semantics().iter().any(|n| n.name() == name && n.visible_bounds().height() > 0.) }
#[test] fn pictures() { shots(SIZES, |ui| ask(ui, "Borealis")); }
#[test] fn picture_after() { let mut ui = open(400., 420.); remove(&mut ui, "Atlas"); ui.save_png(std::path::PathBuf::from(std::env::var("SHOTS").unwrap()).with_file_name("after.png")).unwrap(); }
#[test] fn sound_layout() { sound(SIZES, |ui| ask(ui, "Atlas")) }
#[test] fn needs_a_choice() { let mut ui = open(400., 420.); ui.button("Delete").expect_disabled(); for t in ["Projects", "Atlas", "Borealis", "Comet", "Delta"] { see(&ui, t) } }
#[test] fn cancel_and_escape() {
    for escape in [false, true] { let mut ui = open(400., 420.); ask(&mut ui, "Atlas"); ui.dialog("Delete project?").expect_visible(); see(&ui, "Atlas will be removed for good.");
        if escape { key(&mut ui, Key::Escape) } else { ui.button("Cancel").click(); ui.run_until_idle(); }
        no_see(&ui, "will be removed"); assert!(has(&ui, "Atlas")); }
}
#[test] fn delete_and_undo() {
    let mut ui = open(800., 600.); remove(&mut ui, "Borealis"); assert!(!has(&ui, "Borealis")); see(&ui, "Borealis deleted");
    ui.button("Undo").click(); ui.advance_time(std::time::Duration::from_millis(400)); assert!(has(&ui, "Borealis"));
    let mut y = |t: &str| ui.by_text(t).bounds().y0; let (a, b, c) = (y("Atlas"), y("Borealis"), y("Comet")); assert!(a < b && b < c);
}
#[test] fn deletes_all() { let mut ui = open(800., 600.); for p in ["Atlas", "Borealis", "Comet", "Delta"] { remove(&mut ui, p) } see(&ui, "No projects"); }
