//! Popup stacking, dismissal, placement and long-menu scrolling.

use super::*;
use sagui_core::accesskit::Role;
use sagui_core::reactive::{RwSignal, signal};
use sagui_core::style::{Density, Theme};
use sagui_widgets::{
    MenuItem, SimpleDate, button, combo_box, context_menu, date_picker, menu_bar, popup,
    popup_menu, select, tooltip, vstack,
};

fn key(ui: &mut TestHarness, key: Key) {
    ui.press_key(key, Modifiers::empty());
}

fn shows(ui: &TestHarness, text: &str) -> bool {
    ui.drawn_texts().contains(&text)
}

fn long_menu(n: usize, picked: RwSignal<usize>) -> Vec<MenuItem> {
    (0..n)
        .map(|i| MenuItem::action(format!("Item {i}"), move |_| picked.set(i)))
        .collect()
}

/// A context menu filling a 300x300 window, opened near its top.
fn open_long_menu(picked: RwSignal<usize>) -> TestHarness {
    let mut ui = TestHarness::new(context_menu(
        button("area").frame_height(300.),
        long_menu(200, picked),
    ))
    .with_size(300., 300.);
    ui.right_click_at(Point::new(10., 10.));
    ui
}

fn item_bounds(ui: &mut TestHarness, name: &str) -> Rect {
    ui.by_role(Role::MenuItem).name(name).bounds()
}

fn visible(r: Rect) -> bool {
    r.y0 >= 0. && r.y1 <= 300.
}

#[test]
fn long_menu_scrolls_by_wheel() {
    let picked = signal(usize::MAX);
    let mut ui = open_long_menu(picked);
    ui.wheel_at(Point::new(50., 150.), 0., -1000.);
    let last = item_bounds(&mut ui, "Item 199");
    assert!(visible(last), "{last:?}");
    ui.click_at(last.center());
    assert_eq!(picked.get(), 199);
}

#[test]
fn long_menu_scrolls_by_touch_pan_without_activating() {
    let picked = signal(usize::MAX);
    let mut ui = open_long_menu(picked);
    let before = item_bounds(&mut ui, "Item 0").y0;
    ui.touch(TouchPhase::Started, 0, Point::new(50., 250.));
    ui.touch(TouchPhase::Moved, 0, Point::new(50., 150.));
    ui.touch(TouchPhase::Moved, 0, Point::new(50., 50.));
    ui.touch(TouchPhase::Ended, 0, Point::new(50., 50.));
    assert!(item_bounds(&mut ui, "Item 0").y0 < before - 100.);
    assert!(ui.has_open_popups());
    assert_eq!(picked.get(), usize::MAX);
}

#[test]
fn long_menu_keeps_the_keyboard_row_visible() {
    let picked = signal(usize::MAX);
    let mut ui = open_long_menu(picked);
    key(&mut ui, Key::End);
    assert!(visible(item_bounds(&mut ui, "Item 199")));
    key(&mut ui, Key::Up);
    assert!(visible(item_bounds(&mut ui, "Item 198")));
    key(&mut ui, Key::Home);
    assert!(visible(item_bounds(&mut ui, "Item 0")));
    for _ in 0..30 {
        key(&mut ui, Key::Down);
    }
    assert!(visible(item_bounds(&mut ui, "Item 30")));
    key(&mut ui, Key::Enter);
    assert_eq!(picked.get(), 30);
}

#[test]
fn long_menu_scrollbar_drags_without_activating() {
    let picked = signal(usize::MAX);
    let mut ui = open_long_menu(picked);
    let item = item_bounds(&mut ui, "Item 0");
    // The menu spans the window height; its bar hugs the right edge.
    let x = item.x1 - 2.;
    ui.drag(Point::new(x, 8.), Point::new(x, 290.));
    assert!(visible(item_bounds(&mut ui, "Item 199")));
    assert!(ui.has_open_popups());
    assert_eq!(picked.get(), usize::MAX);
}

#[test]
fn long_submenu_opens_beside_its_scrolled_row() {
    let mut items = long_menu(60, signal(0));
    items.push(MenuItem::submenu(
        "More",
        vec![MenuItem::action("Deep", |_| {})],
    ));
    let mut ui = TestHarness::new(context_menu(button("area").frame_height(300.), items))
        .with_size(500., 300.);
    ui.right_click_at(Point::new(10., 10.));
    key(&mut ui, Key::End);
    let row = item_bounds(&mut ui, "More");
    key(&mut ui, Key::Right);
    let deep = item_bounds(&mut ui, "Deep");
    assert!(deep.x0 >= row.x1 - 10., "{deep:?} {row:?}");
    assert!((deep.y0 - row.y0).abs() < 40., "{deep:?} {row:?}");
}

#[test]
fn long_menu_in_its_own_window_scrolls() {
    let picked = signal(usize::MAX);
    let mut ui =
        TestHarness::new(popup_menu(long_menu(200, picked)).overlay_depth(0)).with_size(200., 300.);
    ui.wheel_at(Point::new(50., 150.), 0., -1000.);
    let last = item_bounds(&mut ui, "Item 199");
    assert!(visible(last), "{last:?}");
}

#[test]
fn long_combo_box_list_reaches_its_last_item() {
    let picked = signal(0usize);
    let items: Vec<String> = (0..200).map(|i| format!("Item {i}")).collect();
    let mut ui = TestHarness::new(vstack((combo_box(picked, items).test_id("combo"),)))
        .with_size(300., 300.);
    click_id(&mut ui, "combo");
    key(&mut ui, Key::End);
    assert!(visible(item_bounds(&mut ui, "Item 199")));
    key(&mut ui, Key::Enter);
    assert_eq!(picked.get(), 199);
}

/// A `popup` whose content holds a select, a combo box, a date picker and a menu bar.
fn form_popup(
    open: RwSignal<bool>,
) -> (TestHarness, RwSignal<Option<&'static str>>, RwSignal<usize>) {
    let rows = signal(vec!["Row 0", "Row 1", "Row 2"]);
    let chosen = signal(None);
    let combo = signal(0usize);
    let date = signal(SimpleDate::new(2026, 3, 10));
    let ui = TestHarness::new(vstack((popup(open, button("anchor"), move || {
        vstack((
            select(rows, |r| *r)
                .label(|r| *r)
                .selected(chosen)
                .test_id("select"),
            combo_box(combo, vec!["Red".into(), "Green".into()]).test_id("combo"),
            date_picker(date).test_id("date"),
            menu_bar(vec![(
                "File",
                vec![MenuItem::submenu(
                    "Export",
                    vec![MenuItem::action("PNG", |_| {})],
                )],
            )])
            .test_id("menubar"),
            tooltip(button("help"), "Helpful tip")
                .delay(std::time::Duration::ZERO)
                .test_id("help"),
            button("footer"),
        ))
        .frame_width(260.)
    }),)))
    .with_size(600., 600.);
    (ui, chosen, combo)
}

fn open_form() -> (
    TestHarness,
    RwSignal<bool>,
    RwSignal<Option<&'static str>>,
    RwSignal<usize>,
) {
    let open = signal(false);
    let (mut ui, chosen, combo) = form_popup(open);
    open.set(true);
    ui.pump_frame();
    assert!(shows(&ui, "footer"));
    (ui, open, chosen, combo)
}

fn click_id(ui: &mut TestHarness, id: &str) {
    let b = ui.by_test_id(id).bounds();
    ui.click_at(b.center());
}

#[test]
fn select_inside_a_popup_keeps_the_popup() {
    let (mut ui, open, chosen, _) = open_form();
    click_id(&mut ui, "select");
    assert!(shows(&ui, "footer") && shows(&ui, "Row 2"));
    key(&mut ui, Key::Down);
    key(&mut ui, Key::Enter);
    assert!(chosen.get().is_some_and(|row| row != "Row 2"));
    assert!(!shows(&ui, "Row 2"), "the list closes after a choice");
    assert!(shows(&ui, "footer") && open.get(), "the container stays");
}

#[test]
fn combo_box_inside_a_popup_keeps_the_popup() {
    let (mut ui, open, _, combo) = open_form();
    click_id(&mut ui, "combo");
    assert!(shows(&ui, "footer"));
    let green = item_bounds(&mut ui, "Green");
    ui.click_at(green.center());
    assert_eq!(combo.get(), 1);
    assert!(shows(&ui, "footer") && open.get());
}

#[test]
fn date_picker_inside_a_popup_keeps_the_popup() {
    let (mut ui, open, _, _) = open_form();
    let field = ui.by_test_id("date").bounds();
    ui.click_at(field.center());
    assert!(shows(&ui, "footer"));
    // Click through the day grid until the calendar closes.
    let mut y = field.y1 + 90.;
    while ui.drawn_texts().contains(&"15") {
        ui.click_at(Point::new(field.x0 + 40., y));
        y += 20.;
        assert!(y < 600.);
    }
    assert!(shows(&ui, "footer") && open.get());
}

#[test]
fn menu_opened_inside_a_popup_closes_alone() {
    let (mut ui, open, _, _) = open_form();
    let bar = ui.by_test_id("menubar").bounds();
    ui.click_at(Point::new(bar.x0 + 20., bar.center().y));
    assert!(shows(&ui, "Export"));
    let export = item_bounds(&mut ui, "Export");
    ui.move_to(export.center());
    assert!(shows(&ui, "PNG") && shows(&ui, "footer"));
    // Escape peels one level at a time.
    key(&mut ui, Key::Escape);
    assert!(!shows(&ui, "PNG") && shows(&ui, "Export") && open.get());
    ui.move_to(Point::new(590., 590.));
    ui.move_to(export.center());
    assert!(shows(&ui, "PNG"), "a dismissed submenu opens again");
    // Left closes only the submenu.
    key(&mut ui, Key::Left);
    assert!(!shows(&ui, "PNG") && shows(&ui, "Export"));
    ui.move_to(Point::new(590., 590.));
    ui.move_to(export.center());
    let png = item_bounds(&mut ui, "PNG");
    ui.click_at(png.center());
    assert!(!shows(&ui, "Export") && !shows(&ui, "PNG"));
    assert!(shows(&ui, "footer") && open.get());
}

#[test]
fn outside_click_closes_down_to_the_clicked_popup() {
    let (mut ui, open, _, _) = open_form();
    click_id(&mut ui, "combo");
    assert!(shows(&ui, "Green"));
    let select = ui.by_test_id("select").bounds();
    ui.click_at(Point::new(select.x0 + 4., select.center().y));
    assert!(!shows(&ui, "Green") && shows(&ui, "footer") && open.get());
    ui.click_at(Point::new(590., 590.));
    assert!(!shows(&ui, "footer") && !open.get());
}

#[test]
fn tooltip_in_a_popup_leaves_other_popups_alone() {
    let (mut ui, open, _, _) = open_form();
    let help = ui.by_test_id("help").bounds();
    ui.move_to(help.center());
    assert!(shows(&ui, "Helpful tip") && shows(&ui, "footer"));
    ui.move_to(Point::new(590., 590.));
    assert!(!shows(&ui, "Helpful tip"));
    assert!(shows(&ui, "footer") && open.get());
}

#[test]
fn tooltip_does_not_replace_a_popup_or_take_the_keyboard() {
    let picked = signal(usize::MAX);
    let mut ui = TestHarness::new(vstack((
        tooltip(button("help"), "Helpful tip")
            .delay(std::time::Duration::ZERO)
            .test_id("help"),
        context_menu(button("area").frame_height(200.), long_menu(3, picked)),
    )))
    .with_size(400., 300.);
    ui.right_click_at(Point::new(20., 100.));
    let help = ui.by_test_id("help").bounds();
    ui.move_to(Point::new(help.x0 + 3., help.center().y));
    assert!(shows(&ui, "Helpful tip") && shows(&ui, "Item 0"));
    key(&mut ui, Key::Down);
    key(&mut ui, Key::Enter);
    assert_eq!(picked.get(), 0);
}

#[test]
fn every_dismissal_resets_is_open_and_allows_reopening() {
    let open = signal(false);
    let mut ui = TestHarness::new(vstack((
        popup(open, button("anchor"), || button("content")),
        context_menu(
            button("area").frame_height(100.),
            vec![MenuItem::action("x", |_| {})],
        ),
    )))
    .with_size(400., 300.);
    let reopen = |ui: &mut TestHarness| {
        open.set(true);
        ui.pump_frame();
        assert!(shows(ui, "content"));
    };
    reopen(&mut ui);
    key(&mut ui, Key::Escape);
    assert!(!open.get() && !shows(&ui, "content"));
    reopen(&mut ui);
    ui.click_at(Point::new(390., 290.));
    assert!(!open.get() && !shows(&ui, "content"));
    reopen(&mut ui);
    // A right click outside is a dismissal too.
    ui.right_click_at(Point::new(20., 110.));
    assert!(!open.get());
    reopen(&mut ui);
}

#[test]
fn closing_one_popup_leaves_another_open() {
    let (first, second) = (signal(false), signal(false));
    let other = signal(0);
    let mut ui = TestHarness::new(vstack((
        popup(first, button("a"), || button("first content")),
        popup(second, button("b"), || button("second content")),
        context_menu(
            button("area").frame_height(100.),
            vec![MenuItem::action("menu row", move |_| other.set(1))],
        ),
    )))
    .with_size(400., 300.);
    ui.right_click_at(Point::new(20., 120.));
    assert!(shows(&ui, "menu row"));
    // A popup whose signal goes from closed to closed, or that was never
    // open, must not touch the menu.
    second.set(false);
    ui.pump_frame();
    assert!(shows(&ui, "menu row"));
    first.set(true);
    ui.pump_frame();
    second.set(true);
    ui.pump_frame();
    assert!(!first.get(), "opening a second top level popup replaces");
    first.set(false);
    ui.pump_frame();
    assert!(shows(&ui, "second content") && second.get());
}

#[test]
fn popup_nested_in_a_popup_keeps_its_container() {
    let (outer, inner) = (signal(false), signal(false));
    let mut ui = TestHarness::new(vstack((popup(outer, button("a"), move || {
        vstack((
            button("outer content"),
            popup(inner, button("b"), || button("inner content")),
        ))
    }),)))
    .with_size(400., 400.);
    outer.set(true);
    ui.pump_frame();
    inner.set(true);
    ui.pump_frame();
    assert!(shows(&ui, "outer content") && shows(&ui, "inner content"));
    key(&mut ui, Key::Escape);
    assert!(outer.get() && !inner.get() && shows(&ui, "outer content"));
}

/// Opens a combo box sitting at the bottom of the window and returns the field
/// and the first row of its menu.
fn bottom_combo(density: Density, height: Option<f64>) -> (Rect, Rect) {
    let mut field = combo_box(signal(0usize), vec!["Red".into(), "Green".into()]).test_id("combo");
    if let Some(h) = height {
        field = field.frame_height(h);
    }
    let mut ui = TestHarness::builder()
        .size(300., 300.)
        .theme(Theme::indigo().density(density))
        .mount(|| {
            vstack((
                button("spacer").frame_height(300. - height.unwrap_or(48.) - 4.),
                field,
            ))
            .spacing(0.)
        });
    let b = ui.by_test_id("combo").bounds();
    ui.click_at(b.center());
    let last = item_bounds(&mut ui, "Green");
    (b, last)
}

#[test]
fn dropdown_flips_above_the_real_opener_height() {
    for (density, height) in [
        (Density::Compact, None),
        (Density::Comfortable, None),
        (Density::Touch, None),
        (Density::Comfortable, Some(80.)),
    ] {
        let (field, last) = bottom_combo(density, height);
        // Menu bottom is the last row plus 4 of padding, 2 above the field.
        assert!(
            (last.y1 + 4. - (field.y0 - 2.)).abs() < 0.5,
            "{density:?} {height:?}: {field:?} {last:?}"
        );
    }
}

#[test]
fn context_menu_near_the_bottom_opens_at_the_pointer() {
    let mut ui = TestHarness::new(context_menu(
        button("area").frame_height(300.),
        vec![MenuItem::action("only", |_| {})],
    ))
    .with_size(300., 300.);
    ui.right_click_at(Point::new(20., 290.));
    let row = item_bounds(&mut ui, "only");
    assert!((row.y1 + 4. - 290.).abs() < 0.5, "{row:?}");
}
