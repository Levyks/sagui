//! Views in table cells, and the reactive tone of a badge.
#![cfg(feature = "headless")]

use sagui::core::accesskit::Role;
use sagui::core::render::RenderCommand;
use sagui::headless::TestApp;
use sagui::prelude::*;

/// Left edge and colour of a drawn text.
fn drawn(ui: &TestApp, wanted: &str) -> (f64, Color) {
    ui.commands()
        .iter()
        .find_map(|command| match command {
            RenderCommand::DrawText {
                text,
                origin,
                color,
                ..
            } if text == wanted => Some((origin.x, *color)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{wanted} was not drawn"))
}

#[test]
fn views_in_a_cell_take_their_own_width_and_links_line_up_with_text() {
    let rows = signal(vec![1u32]);
    let mut ui = TestApp::builder().size(600, 200).mount(|| {
        table(rows, |n| *n).columns([
            Column::view("Link", |_: Row<u32>| button("Open").link()),
            Column::view("State", |_: Row<u32>| badge("Paid")),
            Column::view("Field", |_: Row<u32>| {
                text_box(signal(String::new())).accessible_label("Note")
            }),
        ])
    });
    let header = ui.by_role(Role::ColumnHeader).name("Link").bounds();
    let column = header.width();
    assert_eq!(drawn(&ui, "Open").0, drawn(&ui, "Link").0);
    let badge = ui.by_text("Paid").bounds();
    assert!(badge.width() < column / 2.0, "{badge:?} in {column}");
    assert!(ui.input("Note").bounds().width() > column / 2.0);
}

#[test]
fn a_badge_tone_can_change() {
    let tone = signal(BadgeTone::Success);
    let mut ui = TestApp::builder()
        .size(200, 100)
        .mount(|| badge("Paid").tone(tone));
    let colors = ui.theme().colors;
    assert_eq!(drawn(&ui, "Paid").1, colors.success);
    tone.set(BadgeTone::Danger);
    ui.pump_frame();
    assert_eq!(drawn(&ui, "Paid").1, colors.danger);
}
