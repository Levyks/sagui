#![cfg(feature = "headless")]
use sagui::{core::{accesskit::Role, style::Theme}, headless::TestApp, prelude::*};

#[test]
fn render() {
    std::fs::create_dir_all("../../target/review").unwrap();
    for (name, theme) in [("light", Theme::indigo()), ("dark", Theme::indigo().dark())] {
        let mut ui = TestApp::builder().size(300, 420).theme(theme).pixels().reduced_motion(false).mount(|| {
            let rows = signal((0..12u32).collect::<Vec<_>>());
            list(rows, |n| *n)
                .format_label(|n| format!("Item {n}"))
                .group_by(|n| if *n < 4 { "Fruit" } else if *n < 8 { "Grain" } else { "Roots" })
                .separators()
                .collapsible_groups()
        });
        let save = |ui: &mut TestApp, step: &str| ui.save_png(format!("../../target/review/fold-{name}-{step}.png")).unwrap();
        save(&mut ui, "0-open");
        ui.by_role(Role::Button).name("Fruit").click();
        ui.pump_frame();
        ui.advance_time(std::time::Duration::from_millis(50));
        save(&mut ui, "1-closing");
        ui.advance_time(std::time::Duration::from_millis(300));
        save(&mut ui, "2-closed");
        ui.by_role(Role::Button).name("Fruit").click();
        ui.pump_frame();
        ui.advance_time(std::time::Duration::from_millis(50));
        save(&mut ui, "3-opening");
    }
}
