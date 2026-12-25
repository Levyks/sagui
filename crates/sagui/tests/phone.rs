//! What phones have: pages with a way back, sheets, a bar along the bottom, pulling,
//! swiping and zooming.
#![cfg(feature = "headless")]
use sagui::{
    core::accesskit::Role,
    core::geometry::Vec2,
    core::touch::TouchPhase::{self, Ended, Moved, Started},
    headless::{self, TestHarness},
    prelude::*,
};
use std::time::Duration;

fn phone(view: impl View) -> TestHarness {
    sagui::use_text_tools();
    let theme = Theme::sagui().density(Density::Touch);
    let mut ui = TestHarness::new(view)
        .with_size(360.0, 720.0)
        .with_touch_screen();
    ui = ui.bind_theme(theme);
    ui.pump_frame();
    ui
}

fn wait(ui: &mut TestHarness, ms: u64) {
    for _ in 0..ms / 16 + 1 {
        ui.advance_time(Duration::from_millis(16));
        ui.pump_frame();
    }
}

/// One finger from `from` to `to`, slowly enough not to throw anything.
fn swipe(ui: &mut TestHarness, from: Point, to: Point) {
    ui.touch(Started, 0, from);
    for step in 1..=10 {
        ui.advance_time(Duration::from_millis(16));
        ui.touch(Moved, 0, from.lerp(to, f64::from(step) / 10.0));
    }
    ui.advance_time(Duration::from_millis(200));
    ui.touch(Ended, 0, to);
    ui.pump_frame();
}

fn shows(ui: &TestHarness, text: &str) -> bool {
    ui.drawn_texts().contains(&text)
}

#[test]
fn pages_open_over_each_other_and_back_closes_them() {
    let pages = Pages::new();
    let name = signal(String::from("kept"));
    let mut ui = phone(page_stack(
        pages,
        col![
            text_box(name),
            button("Open").on_click(move || pages.push("Details", || label("More")))
        ],
    ));
    assert!(!ui.go_back(), "nothing to close on the first page");
    let open = ui.by_role(Role::Button).name("Open").center();
    ui.tap_at(open);
    wait(&mut ui, 400);
    assert!(shows(&ui, "Details") && shows(&ui, "More") && !shows(&ui, "Open"));

    assert!(ui.go_back());
    wait(&mut ui, 400);
    assert!(shows(&ui, "Open") && shows(&ui, "kept") && !shows(&ui, "More"));

    // The arrow in the bar does the same.
    ui.tap_at(open);
    wait(&mut ui, 400);
    let back = ui.by_role(Role::Button).name("Back").center();
    ui.tap_at(back);
    wait(&mut ui, 400);
    assert_eq!(pages.depth(), 0);
    assert!(shows(&ui, "Open"));
}

#[test]
fn a_view_of_the_app_can_handle_back() {
    let editing = signal(true);
    let mut ui = phone(label("Page").on_back(editing, move || editing.set(false)));
    assert!(ui.go_back());
    assert!(!editing.get());
    assert!(!ui.go_back());
}

#[test]
fn a_dialog_is_a_sheet_on_a_phone_and_is_pulled_down_to_close() {
    let open = signal(true);
    let content = || col![label("Inside").height(200.0)];
    let mut ui = phone(dialog(open, content).title("Title"));
    wait(&mut ui, 400);
    let sheet = ui.by_role(Role::Dialog).bounds();
    assert!(
        (sheet.y1 - 720.0).abs() < 1.0 && sheet.width() > 350.0,
        "{sheet:?}"
    );
    let at = Point::new(180.0, sheet.y0 + 40.0);
    // A little is not enough.
    swipe(&mut ui, at, at + Vec2::new(0.0, 30.0));
    wait(&mut ui, 400);
    assert!(open.get());
    assert_eq!(ui.by_role(Role::Dialog).bounds(), sheet);
    swipe(&mut ui, at, at + Vec2::new(0.0, 200.0));
    assert!(!open.get());
}

#[test]
fn a_theme_can_keep_dialogs_in_the_middle_of_a_phone() {
    let open = signal(true);
    let theme = Theme::sagui()
        .density(Density::Touch)
        .configure(|t| t.floating.sheets = false);
    let mut ui = phone(dialog(open, || label("Inside"))).bind_theme(theme);
    wait(&mut ui, 400);
    let dialog = ui.by_role(Role::Dialog).bounds();
    assert!(dialog.y0 > 200.0 && dialog.y1 < 520.0, "{dialog:?}");
}

#[test]
fn a_press_beside_a_bottom_sheet_closes_it_on_any_screen() {
    let open = signal(true);
    let mut ui = TestHarness::new(bottom_sheet(open, || label("Inside"))).with_size(1000., 700.);
    wait(&mut ui, 400);
    let sheet = ui.by_role(Role::Dialog).bounds();
    assert!((sheet.y1 - 700.0).abs() < 1.0 && sheet.width() < 700.0);
    ui.click_at(Point::new(500.0, sheet.y0 + 20.0));
    assert!(open.get());
    ui.click_at(Point::new(500.0, 20.0));
    assert!(!open.get());
}

#[test]
fn a_select_opens_at_the_bottom_of_a_phone() {
    let items = signal(vec!["One".to_owned(), "Two".to_owned()]);
    let chosen = signal(None::<String>);
    let mut ui = phone(col![
        select(items, String::clone)
            .format_label(String::clone)
            .selected(chosen)
    ]);
    ui.tap_at(Point::new(60.0, 20.0));
    wait(&mut ui, 100);
    let two = ui.by_role(Role::ListBoxOption).name("Two").center();
    assert!(two.y > 600.0, "{two:?}");
    ui.tap_at(two);
    assert_eq!(chosen.get().as_deref(), Some("Two"));
}

fn places(count: usize) -> Vec<NavItem> {
    (0..count)
        .map(|i| nav_item(format!("Place {i}"), label(format!("Page {i}"))))
        .collect()
}

#[test]
fn navigation_is_a_bar_on_a_phone() {
    let at = signal(0);
    let mut ui = phone(
        navigation_view(at, places(4))
            .display_mode(PaneDisplayMode::Auto)
            .bottom_bar(),
    );
    let third = ui.by_role(Role::Link).name("Place 2").center();
    assert!(third.y > 640.0);
    ui.tap_at(third);
    assert_eq!(at.get(), 2);
    assert!(shows(&ui, "Page 2"));
    ui.assert_accessible();
}

#[test]
fn a_bar_with_too_many_places_opens_the_pane_and_back_closes_it() {
    let at = signal(0);
    let mut ui = phone(
        navigation_view(at, places(8))
            .display_mode(PaneDisplayMode::Auto)
            .bottom_bar(),
    );
    ui.tap_at(Point::new(340.0, 700.0));
    wait(&mut ui, 400);
    assert!(shows(&ui, "Place 7"));
    assert!(ui.go_back());
    wait(&mut ui, 400);
    assert!(!shows(&ui, "Place 7"));
    ui.tap_at(Point::new(340.0, 700.0));
    wait(&mut ui, 400);
    let last = ui.by_role(Role::Link).name("Place 7").center();
    ui.tap_at(last);
    wait(&mut ui, 400);
    assert_eq!(at.get(), 7);
}

#[test]
fn pulling_a_list_down_loads_again() {
    let (busy, loads) = (signal(false), signal(0));
    let list = scroll_viewer(label("Rows").height(2000.0));
    let again = move || {
        loads.update(|n| *n += 1);
        busy.set(true);
    };
    let mut ui = phone(pull_to_refresh(busy, again, list));
    let top = Point::new(180.0, 100.0);
    swipe(&mut ui, top, top + Vec2::new(0.0, 30.0));
    assert_eq!(loads.get(), 0, "too short");
    swipe(&mut ui, top, top + Vec2::new(0.0, 250.0));
    assert_eq!(loads.get(), 1);
    swipe(&mut ui, top, top + Vec2::new(0.0, 250.0));
    assert_eq!(loads.get(), 1, "one at a time");
    busy.set(false);
    // Away from its start, a pull only scrolls.
    swipe(&mut ui, Point::new(180.0, 600.0), Point::new(180.0, 100.0));
    swipe(&mut ui, top, top + Vec2::new(0.0, 250.0));
    assert_eq!(loads.get(), 1);
}

#[test]
fn a_swiped_row_uncovers_its_actions() {
    let (removed, kept) = (signal(0), signal(0));
    let row = || {
        let content = row![label("Row"), spacer(), label("End")].padding(20);
        swipe_actions(content.width(360.0)).trailing([
            swipe_action("Keep", move || kept.update(|n| *n += 1)),
            swipe_action("Remove", move || removed.update(|n| *n += 1)).danger(),
        ])
    };
    let mut ui = phone(scroll_viewer(col![row(), label("Tall").height(2000.0)]));
    let (right, y) = (330.0, 30.0);
    // Up and down belongs to the page.
    swipe(&mut ui, Point::new(right, y), Point::new(right, y - 20.0));
    swipe(&mut ui, Point::new(right, y), Point::new(right, y + 60.0));
    wait(&mut ui, 400);
    swipe(&mut ui, Point::new(right, y), Point::new(right - 120.0, y));
    wait(&mut ui, 400);
    assert!(shows(&ui, "Keep") && shows(&ui, "Remove"));
    ui.tap_at(Point::new(340.0, y));
    wait(&mut ui, 400);
    assert_eq!((removed.get(), kept.get()), (1, 0));
    assert!(!shows(&ui, "Keep"), "closed again");
    // All the way does it at once, also from the empty middle.
    swipe(&mut ui, Point::new(280.0, y), Point::new(5.0, y));
    assert_eq!(removed.get(), 2);
    ui.assert_accessible();
}

#[test]
fn two_fingers_enlarge_and_one_moves() {
    let inner = NodeRef::new();
    let view = zoomable(label("Map").bind_ref(inner.clone()))
        .width(300.0)
        .height(300.0);
    let mut ui = phone(col![view].align(Alignment::Start));
    let touch = |ui: &mut TestHarness, phase: TouchPhase, finger, x, y| {
        ui.touch(phase, finger, Point::new(x, y));
        ui.pump_frame();
    };
    let width = |ui: &TestHarness| ui.bounds_of(inner.id().unwrap()).width();
    let before = width(&ui);
    touch(&mut ui, Started, 0, 100.0, 150.0);
    touch(&mut ui, Started, 1, 200.0, 150.0);
    touch(&mut ui, Moved, 0, 50.0, 150.0);
    touch(&mut ui, Moved, 1, 250.0, 150.0);
    touch(&mut ui, Ended, 1, 250.0, 150.0);
    touch(&mut ui, Ended, 0, 50.0, 150.0);
    assert!((width(&ui) - before * 2.0).abs() < 2.0, "{}", width(&ui));
    let left = ui.bounds_of(inner.id().unwrap()).x0;
    swipe(&mut ui, Point::new(100.0, 150.0), Point::new(140.0, 150.0));
    assert!(ui.bounds_of(inner.id().unwrap()).x0 > left + 20.0);
}

#[test]
fn holding_the_gap_between_words_takes_a_word() {
    let text = signal(String::from("one two"));
    let mut ui = phone(col![text_box(text)]);
    let mut words = Vec::new();
    for x in 14..90 {
        let at = Point::new(f64::from(x), 22.0);
        ui.touch(Started, 0, at);
        wait(&mut ui, 600);
        ui.touch(Ended, 0, at);
        ui.press_key(Key::Char('c'), Modifiers::CTRL);
        words.push(ui.clipboard_text().unwrap_or_default());
    }
    words.dedup();
    assert_eq!(words, ["one", "two"]);
}

#[test]
fn a_finger_moves_a_tab_at_once_where_all_fit() {
    let order = signal(vec!["One", "Two", "Three"]);
    let tabs = tab_control(signal(0), move || {
        let names = order.get().into_iter();
        names
            .map(|name| tab_factory_item(name, name, move |tree| label(name).build(tree)))
            .collect::<Vec<_>>()
    })
    .on_reorder(move |m: Reorder<String>| {
        order.update(|o| {
            m.apply(o, |n| n.to_string());
        });
    });
    let mut ui = phone(tabs.height(200.0));
    let from = ui.by_role(Role::Tab).name("One").center();
    let to = ui.by_role(Role::Tab).name("Three").bounds();
    swipe(&mut ui, from, Point::new(to.x1 - 4.0, from.y));
    assert_eq!(order.get(), ["Two", "Three", "One"]);
}

#[test]
fn holding_opens_the_context_menu_and_lifting_does_not_press() {
    let clicks = signal(0);
    let menu = vec![MenuItem::action("Rename", |_| {})];
    let view = button("File").on_click(move || clicks.update(|n| *n += 1));
    let mut ui = phone(col![context_menu(view, menu)]);
    let at = ui.by_role(Role::Button).name("File").center();
    ui.touch(Started, 0, at);
    wait(&mut ui, 700);
    assert!(ui.has_open_popups());
    ui.touch(Ended, 0, at);
    ui.pump_frame();
    assert!(ui.has_open_popups() && shows(&ui, "Rename"));
    assert_eq!(clicks.get(), 0);
}

/// A field and a button that opens a page with a field of its own.
fn two_pages(pages: Pages, open: &NodeRef) -> impl View {
    let (below, above) = (signal(String::new()), signal(String::new()));
    page_stack(
        pages,
        col![
            text_box(below).accessible_label("Below"),
            button("Open")
                .on_click(move || {
                    pages.push("Next", move || text_box(above).accessible_label("Above"));
                })
                .bind_ref(open.clone()),
        ],
    )
}

#[test]
fn back_gives_the_focus_to_what_had_it_on_the_page_below() {
    let pages = Pages::new();
    let open = NodeRef::new();
    let mut ui = phone(two_pages(pages, &open));
    let open = open.id().unwrap();
    // By keyboard, with the ring that goes with it.
    while ui.focused() != Some(open) {
        ui.press_key(Key::Tab, Modifiers::empty());
    }
    ui.press_key(Key::Enter, Modifiers::empty());
    wait(&mut ui, 400);
    assert_ne!(ui.focused(), Some(open), "it is out of reach");
    ui.press_key(Key::Tab, Modifiers::empty());
    ui.press_key(Key::Tab, Modifiers::empty());
    assert!(ui.focused().is_some());
    ui.go_back();
    wait(&mut ui, 400);
    assert_eq!(ui.focused(), Some(open));
    // And from two pages up at once.
    ui.press_key(Key::Enter, Modifiers::empty());
    wait(&mut ui, 400);
    pages.push("Third", || button("Third"));
    wait(&mut ui, 400);
    pages.pop_all();
    wait(&mut ui, 400);
    assert_eq!(ui.focused(), Some(open));
}

#[test]
fn with_reduced_motion_a_page_and_a_sheet_are_there_at_once() {
    let (pages, sheet) = (Pages::new(), signal(false));
    let place = NodeRef::new();
    let inner = place.clone();
    let view = col![
        page_stack(pages, label("Home")).flex(1),
        bottom_sheet(sheet, || label("Inside")),
    ];
    let theme = Theme::sagui().density(Density::Touch);
    let mut ui = headless::TestApp::builder()
        .size(360.0, 720.0)
        .theme(theme)
        .reduced_motion(true)
        .mount(|| view);
    pages.push("Next", move || label("Next page").bind_ref(inner.clone()));
    ui.pump_frame();
    let x = ui.bounds_of(place.id().unwrap()).x0;
    assert!(x < 60.0, "still sliding at {x}");
    sheet.set(true);
    ui.pump_frame();
    let sheet = ui.by_role(Role::Dialog).bounds();
    assert!((sheet.y1 - 720.0).abs() < 1.0, "{sheet:?}");
    ui.pump_frame();
    assert!(!ui.is_animating());
}

#[test]
fn one_dialog_can_choose_for_itself() {
    for (sheet, bottom) in [(false, false), (true, true)] {
        let open = signal(true);
        let mut ui = phone(dialog(open, || label("Inside")).sheet(sheet));
        wait(&mut ui, 400);
        let place = ui.by_role(Role::Dialog).bounds();
        assert_eq!((place.y1 - 720.0).abs() < 1.0, bottom, "{place:?}");
    }
    // Touch or not, a narrow window of a desktop application has no sheets.
    let open = signal(true);
    let view = dialog(open, || label("Inside"));
    let mut ui = TestHarness::new(view)
        .with_size(400.0, 720.0)
        .with_touch_screen();
    wait(&mut ui, 400);
    assert!(ui.by_role(Role::Dialog).bounds().y1 < 600.0);
}

#[test]
fn a_page_over_the_bar_goes_from_edge_to_edge() {
    let page = NodeRef::new();
    let content = scroll_viewer(label("Tall").height(2000.0)).bind_ref(page.clone());
    let ui = phone(
        navigation_view(signal(0), vec![nav_item("Home", content)])
            .display_mode(PaneDisplayMode::Auto)
            .bottom_bar(),
    );
    let area = ui.bounds_of(page.id().unwrap());
    let mut ui = ui;
    let bar = ui.by_role(Role::Link).name("Home").bounds();
    assert_eq!((area.x0, area.y0, area.x1), (0.0, 0.0, 360.0));
    assert_eq!(area.y1, bar.y0);
}
