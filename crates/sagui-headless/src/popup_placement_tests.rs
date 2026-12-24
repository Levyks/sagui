//! Regressions for where popups go and what survives a menu.

use super::*;
use sagui_core::accesskit::Role;
use sagui_core::reactive::signal;
use sagui_widgets::{
    MenuItem, PopupPlacement, breakpoints, button, context_menu, popup, select, vstack,
};

fn bounds(ui: &mut TestHarness, name: &str) -> Rect {
    ui.by_role(Role::Button).name(name).bounds()
}

#[test]
fn top_placement_does_not_cover_the_anchor() {
    let open = signal(false);
    let mut ui = TestHarness::new(vstack((
        button("spacer").frame_height(200.),
        popup(open, button("anchor"), || {
            button("content").frame_height(60.)
        })
        .placement(PopupPlacement::Top),
    )))
    .with_size(300., 400.);
    open.set(true);
    ui.pump_frame();
    let (anchor, content) = (bounds(&mut ui, "anchor"), bounds(&mut ui, "content"));
    assert!(content.y1 <= anchor.y0, "{content:?} covers {anchor:?}");
}

#[test]
fn popup_follows_an_owner_moved_by_the_second_layout_pass() {
    let open = signal(true);
    let mut ui = TestHarness::new(vstack((
        breakpoints(|| button("narrow").frame_height(100.))
            .at(600., || button("wide").frame_height(20.)),
        popup(open, button("anchor"), || button("content")),
    )))
    .with_size(300., 400.);
    for width in [700., 300.] {
        // One frame: the band changes during layout.
        ui = ui.with_size(width, 400.);
        let (anchor, content) = (bounds(&mut ui, "anchor"), bounds(&mut ui, "content"));
        assert!(
            (content.y0 - anchor.y1 - 4.).abs() < 0.5,
            "{width}: {anchor:?} {content:?}"
        );
    }
}

#[test]
fn popup_open_on_first_build_is_placed_at_its_anchor() {
    let open = signal(true);
    let mut ui = TestHarness::new(vstack((
        button("spacer").frame_height(100.),
        popup(open, button("anchor"), || button("content")),
    )))
    .with_size(300., 400.);
    ui.pump_frame();
    let (anchor, content) = (bounds(&mut ui, "anchor"), bounds(&mut ui, "content"));
    assert!(
        (content.y0 - anchor.y1 - 4.).abs() < 0.5,
        "{anchor:?} {content:?}"
    );
    assert!(open.get());
}

#[test]
fn long_dropdown_shrinks_instead_of_covering_its_field() {
    let items: Vec<String> = (0..50).map(|i| format!("Item {i}")).collect();
    let mut ui = TestHarness::new(vstack((
        button("spacer").frame_height(100.),
        select(signal(items), |s| s.clone())
            .label(|s| s)
            .test_id("combo"),
    )))
    .with_size(300., 300.);
    let field = ui.by_test_id("combo").bounds();
    ui.click_at(field.center());
    let menu = ui.by_role(Role::ListBox).bounds();
    assert!(
        menu.y0 >= field.y1 || menu.y1 <= field.y0,
        "{menu:?} covers {field:?}"
    );
    assert!(menu.y0 >= 0. && menu.y1 <= 300.);
    ui.press_key(Key::End, Modifiers::empty());
    let last = ui.by_role(Role::ListBoxOption).name("Item 49").bounds();
    assert!(
        last.y0 >= menu.y0 && last.y1 <= menu.y1,
        "{last:?} {menu:?}"
    );
}

#[test]
fn a_popup_opened_by_a_menu_item_outlives_the_menu() {
    let mut ui = TestHarness::new(context_menu(
        button("area").frame_height(200.),
        vec![MenuItem::action("more", |cx| {
            cx.open_popup(Point::new(20., 20.), button("from menu"));
        })],
    ))
    .with_size(300., 300.);
    ui.right_click_at(Point::new(30., 100.));
    let row = ui.by_role(Role::MenuItem).name("more").bounds();
    ui.click_at(row.center());
    ui.by_role(Role::Button).name("from menu").expect_visible();
    ui.by_role(Role::MenuItem).expect_count(0);
}
