#![allow(dead_code)]
use sagui::core::event::{Key, Modifiers};
use sagui::headless::{Role, TestApp};
use sagui::prelude::Theme;

pub fn open(w: f64, h: f64) -> TestApp {
    TestApp::builder().size(w, h).pixels().mount(task::view)
}

/// Pictures for the visual review: smallest, usual and largest size, and dark.
pub fn shots(sizes: [(f64, f64); 2], act: impl Fn(&mut TestApp)) {
    let dir = std::path::PathBuf::from(std::env::var("SHOTS").unwrap());
    std::fs::create_dir_all(&dir).unwrap();
    for (name, (w, h), dark) in [("small", sizes[0], false), ("large", sizes[1], false), ("small-dark", sizes[0], true)] {
        let theme = if dark { Theme::default().dark() } else { Theme::default() };
        let mut ui = TestApp::builder().size(w, h).theme(theme).pixels().mount(task::view);
        ui.save_png(dir.join(format!("{name}.png"))).unwrap();
        flaws(&ui, &dir, name);
        act(&mut ui);
        ui.run_until_idle();
        ui.save_png(dir.join(format!("{name}-used.png"))).unwrap();
        flaws(&ui, &dir, name);
    }
}

/// Notes text that is cut off at the side, which no assertion of sagui reports. It is
/// not a test: some pages may cut on purpose.
fn flaws(ui: &TestApp, dir: &std::path::Path, name: &str) {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("flaws.txt")).unwrap();
    for t in ui.text_runs() {
        let over = (t.bounds.x1 - t.clip.x1).max(t.clip.x0 - t.bounds.x0);
        let seen = t.clip.height() > 0.0 && t.bounds.y0 < t.clip.y1 && t.bounds.y1 > t.clip.y0;
        if over > 1.0 && seen && !t.text.trim().is_empty() {
            writeln!(file, "{name}: {:?} cut off by {over:.0} DIP", t.text).unwrap();
        }
    }
}

/// Nothing sticks out and every control has a name, at both ends of the sizes.
pub fn sound(sizes: [(f64, f64); 2], act: impl Fn(&mut TestApp)) {
    for (w, h) in sizes {
        let mut ui = open(w, h);
        ui.expect_no_overflow();
        ui.assert_accessible();
        act(&mut ui);
        ui.run_until_idle();
        ui.expect_no_overflow();
        ui.assert_accessible();
    }
}

pub fn key(ui: &mut TestApp, key: Key) {
    ui.press_key(key, Modifiers::empty());
    ui.run_until_idle();
}

/// Whether `text` can be seen: painted and inside its clip.
pub fn sees(ui: &TestApp, text: &str) -> bool {
    ui.semantics().iter().any(|n| {
        let r = n.visible_bounds();
        (n.name().contains(text) || n.node.value().is_some_and(|v| v.contains(text))) && r.width() > 0.0 && r.height() > 0.0
    }) || ui.text_runs().iter().any(|t| t.text.contains(text) && {
        let r = t.bounds.intersect(t.clip);
        r.width() > 0.0 && r.height() > 0.0
    })
}

#[track_caller]
pub fn see(ui: &TestApp, text: &str) {
    assert!(sees(ui, text), "{text:?} is not on screen:\n{}", ui.dump());
}

#[track_caller]
pub fn no_see(ui: &TestApp, text: &str) {
    assert!(!sees(ui, text), "{text:?} is still on screen");
}

/// One of a few choices, whether radio buttons, segments or tabs.
#[track_caller]
pub fn choose(ui: &mut TestApp, name: &str) {
    for role in [Role::RadioButton, Role::Tab, Role::Button, Role::ListBoxOption] {
        if ui.semantics().iter().any(|n| n.node.role() == role && n.name() == name) {
            ui.by_role(role).name(name).click();
            ui.run_until_idle();
            return;
        }
    }
    panic!("no choice {name:?}:\n{}", ui.dump());
}

/// Turns the wheel over `row` until `text` can be seen.
#[track_caller]
pub fn wheel_to(ui: &mut TestApp, row: &str, text: &str) {
    let run = ui.text_runs().into_iter().find(|t| t.text.contains(row)).unwrap_or_else(|| panic!("no {row:?}"));
    let at = run.visible_bounds().center();
    for step in [-150.0, 150.0] {
        for _ in 0..40 {
            if sees(ui, text) {
                return;
            }
            ui.wheel_at(at, 0.0, step);
            ui.run_until_idle();
        }
    }
    panic!("{text:?} cannot be scrolled into view");
}
