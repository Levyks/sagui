//! `icon_svg!`: SVG files of an application as icons.
#![cfg(all(feature = "derive", feature = "headless"))]
use sagui::core::accesskit::Role;
use sagui::core::color::Color;
use sagui::core::geometry::Rect;
use sagui::core::render::{FillRule, Icon, PaintCx, RenderCommand, RenderList};
use sagui::headless::TestApp;
use sagui::icon_svg;
use sagui::prelude::*;

const THIN: Icon = icon_svg!("tests/icons/thin-with-group.svg");

fn draw(icon: Icon) -> Vec<RenderCommand> {
    let mut list = RenderList::new();
    PaintCx::new(&mut list, 1.0).draw_icon(icon, Rect::new(0.0, 0.0, 24.0, 24.0), Color::BLACK);
    list.commands().to_vec()
}

#[cfg(feature = "icons")]
#[test]
fn a_lucide_file_gives_the_data_of_sagui_icons() {
    use sagui::icons;
    assert_eq!(icon_svg!("tests/icons/save.svg"), icons::SAVE);
    assert_eq!(
        icon_svg!("tests/icons/circle-check.svg"),
        icons::CIRCLE_CHECK
    );
    assert_eq!(icon_svg!("tests/icons/settings.svg"), icons::SETTINGS);
    assert_eq!(icon_svg!("tests/icons/database.svg"), icons::DATABASE);
    assert_eq!(icon_svg!("tests/icons/calendar.svg"), icons::CALENDAR);
    assert_eq!(icon_svg!("tests/icons/lock.svg"), icons::LOCK);
    assert_eq!(
        icon_svg!("tests/icons/square-terminal.svg"),
        icons::SQUARE_TERMINAL
    );
    assert_eq!(icon_svg!("tests/icons/rotate-ccw.svg"), icons::ROTATE_CCW);
    assert_eq!(icon_svg!("tests/icons/wifi-off.svg"), icons::WIFI_OFF);
    assert_eq!(icon_svg!("tests/icons/trash-2.svg"), icons::TRASH_2);
}

#[test]
fn a_file_without_paint_attributes_is_filled() {
    let commands = draw(icon_svg!("tests/icons/filled-no-attributes.svg"));
    let [RenderCommand::FillPath { path, .. }] = commands.as_slice() else {
        panic!("{commands:?}")
    };
    assert_eq!(path.fill_rule, FillRule::NonZero);
    let bounds = path.bounds();
    assert!((bounds.x0 - 3.0).abs() < 0.51 && (bounds.x1 - 21.0).abs() < 0.51);
    assert!((bounds.y0 - 3.0).abs() < 0.51 && (bounds.y1 - 21.0).abs() < 0.51);
}

#[test]
fn the_fill_rule_of_the_file_is_kept() {
    let commands = draw(icon_svg!("tests/icons/filled-even-odd.svg"));
    let [RenderCommand::FillPath { path, .. }] = commands.as_slice() else {
        panic!("{commands:?}")
    };
    assert_eq!(path.fill_rule, FillRule::EvenOdd);
}

#[test]
fn a_stroke_keeps_its_width_and_the_background_is_left_out() {
    let commands = draw(THIN);
    let [RenderCommand::StrokePath { path, style, .. }] = commands.as_slice() else {
        panic!("{commands:?}")
    };
    // Three quarters of the normal 2.25 units.
    assert!((style.width - 2.25 * 0.75).abs() < 1e-9, "{}", style.width);
    let bounds = path.bounds();
    assert!(bounds.x0 > 2.0 && bounds.x1 < 22.0, "{bounds:?}");
}

#[test]
fn an_icon_of_ones_own_is_a_view() {
    let app = TestApp::new(icon(THIN).accessible_label("Approved"));
    let tree = app.accessibility_tree();
    assert!(
        tree.nodes
            .iter()
            .any(|(_, node)| node.role() == Role::Image && node.label() == Some("Approved"))
    );
}
