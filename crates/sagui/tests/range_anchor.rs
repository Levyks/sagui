//! The row a Shift+click ranges from: once it is deleted, the next one takes its
//! place. One that is only filtered out is kept.
#![cfg(feature = "headless")]
use sagui::{core::accesskit::Role, core::event::Modifiers, headless::TestApp, prelude::*};
use std::collections::HashSet;

type Item = (usize, String);

#[test]
fn a_deleted_anchor_is_replaced_by_the_next_shift_click() {
    for kind in ["list", "table"] {
        let items = signal((0..6).map(|i| (i, format!("R{i}"))).collect::<Vec<Item>>());
        let picked = signal(HashSet::new());
        let mut ui = match kind {
            "list" => TestApp::builder().mount(move || {
                list(items, |i: &Item| i.0)
                    .label(|i| &i.1)
                    .selected_many(picked)
            }),
            _ => TestApp::builder().mount(move || {
                table(items, |i: &Item| i.0)
                    .columns([Column::text("Name", |i: &Item| &i.1)])
                    .selected_many(picked)
            }),
        };
        let click = |ui: &mut TestApp, row: &str, modifiers| {
            let at = match kind {
                "list" => ui.by_role(Role::ListBoxOption).name(row).center(),
                _ => ui.row(row).cell(row).center(),
            };
            ui.click_at_with_modifiers(at, modifiers);
        };
        click(&mut ui, "R1", Modifiers::empty());
        items.update(|all| all.retain(|i| i.0 != 1));
        ui.pump_frame();
        click(&mut ui, "R2", Modifiers::SHIFT);
        click(&mut ui, "R4", Modifiers::SHIFT);
        assert_eq!(picked.get(), HashSet::from([2, 3, 4]), "{kind}");
    }
}
