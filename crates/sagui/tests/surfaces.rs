//! Behaviour of menus, tooltips, splitters, scrollbars and containers.
#![cfg(feature = "headless")]

use sagui::core::render::RenderCommand;
use sagui::headless::TestApp;
use sagui::prelude::*;
use std::time::Duration;

const NUDGE: sagui::core::geometry::Vec2 = sagui::core::geometry::Vec2::new(2.0, 2.0);

/// The fills and their corner radius, ignoring pills and circles.
fn rounded_fills(ui: &TestApp) -> Vec<(Rect, f64, Option<Color>)> {
    ui.commands()
        .iter()
        .filter_map(|c| match c {
            RenderCommand::FillRoundedRect { rect, brush } => Some((
                rect.rect(),
                rect.radii().top_left,
                Some(brush.primary_color()),
            )),
            _ => None,
        })
        .collect()
}

fn text_origin(ui: &TestApp, wanted: &str) -> Option<(Point, Color)> {
    ui.commands().iter().find_map(|c| match c {
        RenderCommand::DrawText {
            text,
            origin,
            color,
            ..
        } if text == wanted => Some((*origin, *color)),
        _ => None,
    })
}

#[test]
fn a_hovered_menu_row_keeps_its_text_colour_on_a_visible_fill() {
    let theme = Theme::sagui();
    let mut ui = TestApp::builder()
        .size(400, 300)
        .theme(theme)
        .mount(|| menu_bar(vec![("File", vec![MenuItem::action("Open", |_| {})])]));
    let (file, _) = text_origin(&ui, "File").unwrap();
    ui.click_at(file + NUDGE);
    let (open, _) = text_origin(&ui, "Open").unwrap();
    ui.move_to(open + NUDGE);
    let (_, color) = text_origin(&ui, "Open").unwrap();
    assert_eq!(color, theme.colors.text);
    assert!(
        rounded_fills(&ui)
            .iter()
            .any(|f| f.2 == Some(theme.colors.hover)),
        "no highlight on the row"
    );
}

#[test]
fn a_menu_item_made_from_an_action_names_its_keys_plainly() {
    let mut ui = TestApp::builder().size(400, 300).mount(|| {
        let save = action("Save")
            .shortcut(KeyChord::new(
                Key::Char('s'),
                Modifiers::CTRL | Modifiers::SHIFT,
            ))
            .run(|| {});
        menu_bar(vec![("File", vec![sagui::widgets::menu::menu_item(save)])])
    });
    let (file, _) = text_origin(&ui, "File").unwrap();
    ui.click_at(file + NUDGE);
    assert!(
        text_origin(&ui, "Ctrl+Shift+S").is_some(),
        "{:?}",
        ui.drawn_texts()
    );
}

#[test]
fn a_tooltip_appears_after_the_delay_without_more_pointer_movement() {
    let mut ui = TestApp::builder()
        .size(400, 300)
        .mount(|| vstack((tooltip(button("Target"), "Helpful"),)).padding(Insets::uniform(20.0)));
    let (target, _) = text_origin(&ui, "Target").unwrap();
    ui.move_to(target + NUDGE);
    ui.advance_time(Duration::from_millis(300));
    assert!(!ui.has_open_popups(), "shown before the delay");
    ui.advance_time(Duration::from_millis(300));
    assert!(ui.has_open_popups(), "not shown after the delay");
}

#[test]
fn a_splitter_is_one_dip_wide_but_easy_to_grab() {
    let ratio = signal(0.5);
    let mut ui = TestApp::builder().size(401, 200).mount(|| {
        hsplitter(
            ratio,
            border(label("L")).test_id("left"),
            border(label("R")).test_id("right"),
        )
    });
    assert_eq!(ui.by_test_id("left").bounds().width(), 200.0);
    assert_eq!(ui.by_test_id("right").bounds().x0, 201.0);
    // Three DIPs away from the line, over a pane, still grabs it.
    ui.drag(Point::new(203.0, 100.0), Point::new(283.0, 100.0));
    assert!(ratio.get() > 0.65, "{}", ratio.get());
}

#[test]
fn a_resting_scrollbar_thumb_is_thin_and_thickens_under_the_pointer() {
    let theme = Theme::sagui();
    let mut ui = TestApp::builder().size(200, 100).theme(theme).mount(|| {
        scroll_viewer(vstack(
            (0..40)
                .map(|i| label(format!("row {i}")))
                .collect::<Vec<_>>(),
        ))
    });
    let thumb = |ui: &TestApp| {
        rounded_fills(ui)
            .into_iter()
            .find(|f| f.2 == Some(theme.colors.scrollbar))
            .unwrap()
            .0
    };
    assert_eq!(thumb(&ui).width(), 4.0);
    ui.move_to(Point::new(196.0, 50.0));
    assert_eq!(thumb(&ui).width(), 8.0);
}

#[test]
fn square_corners_reach_cards_menus_expanders_and_tabs() {
    let open = signal(true);
    let page = signal(0);
    let mut ui = TestApp::builder()
        .size(400, 500)
        .theme(Theme::sagui().radius(0.0))
        .mount(move || {
            vstack((
                menu_bar(vec![("File", vec![MenuItem::action("Open", |_| {})])]),
                card(label("card")),
                group_box("Group", label("inside")),
                expander("More", open, label("body")),
                tab_control(page, vec![tab_item("One", label("page"))]).style(TabStyle::Card),
            ))
        });
    let (file, _) = text_origin(&ui, "File").unwrap();
    ui.click_at(file + NUDGE);
    // Shadow layers are translucent and stay soft.
    let round: Vec<_> = rounded_fills(&ui)
        .into_iter()
        .filter(|f| f.1 > 0.0 && f.2.is_some_and(|c| c.a == 255))
        .collect();
    assert!(round.is_empty(), "{round:?}");
}

fn page(notes: Toasts) -> impl View {
    toast_host(notes, label("page"))
}

#[test]
fn toasts_queue_beyond_the_visible_limit_and_leave_after_their_time() {
    let notes = std::rc::Rc::new(std::cell::Cell::new(None));
    let out = notes.clone();
    let mut ui = TestApp::builder().size(500, 400).mount(move || {
        let handle = toasts();
        out.set(Some(handle));
        page(handle)
    });
    let notes: Toasts = notes.get().unwrap();
    notes.show("one");
    notes.show("two").duration(Duration::from_secs(20));
    notes.show("three").persistent();
    notes.show("four");
    ui.pump_frame();
    assert!(ui.drawn_texts().contains(&"three"));
    assert!(!ui.drawn_texts().contains(&"four"), "over the limit");
    ui.advance_time(Duration::from_secs(1));
    ui.advance_time(Duration::from_secs(5));
    assert!(!ui.drawn_texts().contains(&"one"));
    assert!(ui.drawn_texts().contains(&"two"));
    assert!(
        ui.drawn_texts().contains(&"four"),
        "queued one takes its place"
    );
}

#[test]
fn a_toast_waits_while_the_pointer_or_focus_is_on_it() {
    let notes = std::rc::Rc::new(std::cell::Cell::new(None));
    let out = notes.clone();
    let undone = signal(false);
    let mut ui = TestApp::builder().size(500, 400).mount(move || {
        let handle = toasts();
        out.set(Some(handle));
        page(handle)
    });
    let notes: Toasts = notes.get().unwrap();
    notes
        .success("Deleted")
        .action("Undo", move || undone.set(true));
    ui.pump_frame();
    let (at, _) = text_origin(&ui, "Deleted").unwrap();
    ui.move_to(at + NUDGE);
    ui.advance_time(Duration::from_secs(30));
    assert!(ui.drawn_texts().contains(&"Deleted"), "left while hovered");
    ui.move_to(Point::new(1.0, 1.0));
    ui.press_key(Key::Tab, Modifiers::empty());
    ui.advance_time(Duration::from_secs(30));
    assert!(ui.drawn_texts().contains(&"Deleted"), "left while focused");
    ui.press_key(Key::Enter, Modifiers::empty());
    assert!(undone.get());
    assert!(!ui.drawn_texts().contains(&"Deleted"));
}

#[test]
fn toasts_are_announced_by_level_and_their_buttons_are_named() {
    let notes = std::rc::Rc::new(std::cell::Cell::new(None));
    let out = notes.clone();
    let mut ui = TestApp::builder().size(500, 400).mount(move || {
        let handle = toasts();
        out.set(Some(handle));
        page(handle)
    });
    let notes: Toasts = notes.get().unwrap();
    notes.success("Saved");
    notes.danger("Failed");
    ui.pump_frame();
    let tree = ui.accessibility_tree();
    let live = |label: &str| {
        tree.nodes
            .iter()
            .find(|(_, n)| n.label() == Some(label))
            .map(|(_, n)| (n.role(), n.live()))
    };
    use sagui::core::accesskit::{Live, Role};
    assert_eq!(live("Saved"), Some((Role::Status, Some(Live::Polite))));
    assert_eq!(live("Failed"), Some((Role::Alert, Some(Live::Assertive))));
    assert!(live("Close").is_some());
    ui.assert_accessible();
}

#[test]
fn dialog_buttons_end_the_row_and_stack_when_they_do_not_fit() {
    let mut ui = TestApp::builder().size(400, 300).mount(|| {
        vstack((dialog_buttons((
            button("Cancel"),
            button("Remove").danger(),
        )),))
    });
    let cancel = ui.button("Cancel").bounds();
    let remove = ui.button("Remove").bounds();
    assert_eq!(remove.x1, 400.0);
    assert_eq!(cancel.y0, remove.y0);
    assert_eq!(remove.x0 - cancel.x1, 8.0);
    ui.resize(100, 300);
    let cancel = ui.button("Cancel").bounds();
    let remove = ui.button("Remove").bounds();
    assert!(cancel.y1 <= remove.y0, "{cancel:?} {remove:?}");
}

#[test]
fn tabs_that_do_not_fit_are_listed_by_the_overflow_button() {
    let selected = signal(0usize);
    let mut ui = TestApp::builder().size(260, 200).mount(move || {
        let tabs: Vec<_> = ["General", "Network", "Security", "Advanced", "About"]
            .into_iter()
            .map(|name| tab_item(name, label("page")))
            .collect();
        tab_control(selected, tabs)
    });
    ui.button("More").click();
    ui.pump_frame();
    ui.by_role(sagui::core::accesskit::Role::MenuItem)
        .name("About")
        .click();
    assert_eq!(selected.get(), 4);
}

#[test]
fn tabs_draw_their_badge_and_close_only_on_the_close_square() {
    let selected = signal(0usize);
    let closed = signal(usize::MAX);
    let ui_tabs = move || {
        tab_control(
            selected,
            vec![
                tab_item("Inbox", label("a")).badge("12"),
                tab_item("Sent", label("b")),
            ],
        )
        .on_close(move |i| closed.set(i))
    };
    let mut ui = TestApp::builder().size(500, 200).mount(ui_tabs);
    assert!(ui.drawn_texts().contains(&"12"));
    let tab = ui
        .by_role(sagui::core::accesskit::Role::Tab)
        .name("Sent")
        .bounds();
    // Just left of the close square still selects.
    ui.click_at(Point::new(tab.x1 - 30.0, tab.center().y));
    assert_eq!((selected.get(), closed.get()), (1, usize::MAX));
    ui.click_at(Point::new(tab.x1 - 14.0, tab.center().y));
    assert_eq!(closed.get(), 1);
}

#[test]
fn breadcrumbs_move_their_middle_into_a_menu_when_space_is_short() {
    let visited = signal(String::new());
    let trail = move || {
        let step = |name: &'static str| crumb(name).on_click(move || visited.set(name.to_string()));
        vstack((breadcrumbs(vec![
            step("Sites"),
            step("Northern region"),
            step("Substation twelve"),
            step("Meter"),
        ]),))
    };
    let mut ui = TestApp::builder().size(600, 300).mount(trail);
    assert!(ui.drawn_texts().contains(&"Northern region"));
    ui.resize(220, 300);
    assert!(!ui.drawn_texts().contains(&"Northern region"));
    assert!(ui.drawn_texts().contains(&"Sites") && ui.drawn_texts().contains(&"Meter"));
    ui.button("More").click();
    ui.pump_frame();
    ui.by_role(sagui::core::accesskit::Role::MenuItem)
        .name("Northern region")
        .click();
    assert_eq!(visited.get(), "Northern region");
}

#[test]
fn breadcrumbs_work_from_the_keyboard_and_the_last_step_is_not_a_target() {
    let visited = signal(0usize);
    let mut ui = TestApp::builder().size(600, 100).mount(move || {
        breadcrumbs(vec![
            crumb("One").on_click(move || visited.set(1)),
            crumb("Two").on_click(move || visited.set(2)),
            crumb("Three").on_click(move || visited.set(3)),
        ])
    });
    ui.press_key(Key::Tab, Modifiers::empty());
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(visited.get(), 2, "starts on the parent");
    ui.press_key(Key::Left, Modifiers::empty());
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(visited.get(), 1);
    let (at, _) = text_origin(&ui, "Three").unwrap();
    ui.click_at(at + NUDGE);
    assert_eq!(visited.get(), 1);
}

#[test]
fn skeletons_and_empty_states_lay_out_from_the_theme() {
    let mut ui = TestApp::builder().size(400, 400).mount(|| {
        vstack((
            skeleton_text(3),
            skeleton().size(40.0, 40.0),
            empty_state("Nothing here")
                .description("Add something.")
                .action(button("Add")),
        ))
    });
    assert!(ui.drawn_texts().contains(&"Nothing here"));
    let add = ui.button("Add").bounds();
    assert!((add.center().x - 200.0).abs() < 1.0, "{add:?}");
}

#[test]
fn surfaces_follow_oversized_metrics_and_type() {
    let theme = Theme::sagui().configure(|t| {
        t.metrics.control_height = 60.0;
        t.metrics.row_height = 70.0;
        t.floating.row_height = 66.0;
        t.tabs.height = 64.0;
        t.typography.body.size = 28.0;
        t.typography.label.size = 28.0;
        t.typography.caption.size = 24.0;
    });
    let mut ui = TestApp::builder().size(900, 700).theme(theme).mount(|| {
        vstack((
            breadcrumbs(vec![crumb("Home"), crumb("Here")]),
            tab_control(signal(0), vec![tab_item("Tab", label("page")).badge("9")]),
            context_menu(button("Area"), vec![MenuItem::action("Item", |_| {})]),
        ))
    });
    assert_eq!(
        ui.by_role(sagui::core::accesskit::Role::Tab)
            .name("Tab")
            .bounds()
            .height(),
        60.0
    );
    let at = ui.button("Area").bounds().center();
    ui.right_click_at(at);
    let item = ui
        .by_role(sagui::core::accesskit::Role::MenuItem)
        .name("Item")
        .bounds();
    assert_eq!(item.height(), 66.0);
    // Every line of text these widgets drew is in the large type. The button's own
    // label is not one of them.
    for run in ui.text_runs() {
        assert!(run.text == "Area" || run.bounds.height() >= 24.0, "{run:?}");
    }
}

#[test]
fn the_tooltip_modifier_shows_the_same_card_on_any_view_after_the_delay() {
    let mut ui = TestApp::builder().size(500, 300).mount(|| {
        vstack((
            label("plain").tooltip("Says what it is"),
            label("next").tooltip("And the next one"),
        ))
        .gap(40)
    });
    let at = |ui: &TestApp, text: &str| text_origin(ui, text).unwrap().0 + NUDGE;
    ui.move_to(at(&ui, "plain"));
    assert!(
        !ui.drawn_texts().contains(&"Says what it is"),
        "waits first"
    );
    ui.advance_time(Duration::from_millis(500));
    assert!(ui.drawn_texts().contains(&"Says what it is"));
    ui.by_role(sagui::core::accesskit::Role::Tooltip)
        .name("Says what it is")
        .expect_visible();
    // A neighbour shows its own at once.
    ui.move_to(at(&ui, "next"));
    assert!(ui.drawn_texts().contains(&"And the next one"));
    assert!(!ui.drawn_texts().contains(&"Says what it is"));
}

#[test]
fn a_tooltip_can_hold_a_view() {
    let mut ui = TestApp::builder().size(500, 300).mount(|| {
        vstack((tooltip_view(button("Help"), || {
            vstack((label("First line"), label("Second line")))
        }),))
    });
    let help = ui.button("Help").bounds().center();
    ui.move_to(help);
    ui.advance_time(Duration::from_millis(500));
    assert!(ui.drawn_texts().contains(&"First line"));
    assert!(ui.drawn_texts().contains(&"Second line"));
    ui.move_to(Point::new(490.0, 290.0));
    assert!(!ui.drawn_texts().contains(&"First line"));
}

fn menu_fixture() -> (TestApp, RwSignal<&'static str>, RwSignal<bool>) {
    let picked = signal("");
    let checked = signal(false);
    let item = move |name: &'static str| MenuItem::action(name, move |_| picked.set(name));
    let mut ui = TestApp::builder().size(400, 400).mount(move || {
        context_menu(
            button("Area"),
            vec![
                item("Rename"),
                item("Reload"),
                item("Settings"),
                MenuItem::checkable("Wrap lines", checked),
                item("Delete all").danger(),
            ],
        )
    });
    let area = ui.button("Area").bounds().center();
    ui.right_click_at(area);
    (ui, picked, checked)
}

#[test]
fn typing_letters_goes_to_the_menu_item_and_a_pause_starts_over() {
    let (mut ui, picked, _) = menu_fixture();
    ui.press_key(Key::Char('r'), Modifiers::empty());
    ui.press_key(Key::Char('e'), Modifiers::empty());
    ui.press_key(Key::Char('l'), Modifiers::empty());
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(picked.get(), "Reload");

    let (mut ui, picked, _) = menu_fixture();
    ui.press_key(Key::Char('r'), Modifiers::empty());
    ui.advance_time(Duration::from_secs(2));
    ui.advance_time(Duration::from_millis(1));
    ui.press_key(Key::Char('s'), Modifiers::empty());
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(picked.get(), "Settings");
}

#[test]
fn checked_items_toggle_and_show_a_mark_and_danger_items_are_red() {
    let (mut ui, _, checked) = menu_fixture();
    let red = Theme::sagui().light().colors.danger;
    let colour_of = |ui: &TestApp, wanted: &str| {
        ui.commands().iter().find_map(|command| match command {
            RenderCommand::DrawText { text, color, .. } if text == wanted => Some(*color),
            _ => None,
        })
    };
    assert_eq!(colour_of(&ui, "Delete all"), Some(red));
    assert_ne!(colour_of(&ui, "Rename"), Some(red));
    let before = ui.commands().len();
    let item = |ui: &mut TestApp| {
        ui.by_role(sagui::core::accesskit::Role::MenuItemCheckBox)
            .name("Wrap lines")
            .click()
    };
    item(&mut ui);
    assert!(checked.get());
    let area = ui.button("Area").bounds().center();
    ui.right_click_at(area);
    assert!(ui.commands().len() > before, "the check mark is drawn");
}

#[test]
fn navigation_badges_are_drawn_and_read_out() {
    let ui = TestApp::builder().size(500, 300).mount(|| {
        navigation_view(
            signal(0),
            vec![nav_item("Alarms", label("page")).badge("7")],
        )
    });
    assert!(ui.drawn_texts().contains(&"7"));
    let tree = ui.accessibility_tree();
    let (_, node) = tree
        .nodes
        .iter()
        .find(|(_, n)| n.label() == Some("Alarms"))
        .unwrap();
    assert_eq!(node.description(), Some("7"));
}

#[cfg(feature = "locale-pt-br")]
mod shortcut_names {
    use super::*;
    use sagui::localization::{Message, packs};

    #[test]
    fn a_locale_names_the_keys_of_a_shortcut() {
        let german = packs::brazilian_portuguese()
            .with_override(Message::KeyCtrl, "Strg")
            .with_override(Message::KeyShift, "Umschalt");
        let mut ui = TestApp::builder().size(400, 300).locale(german).mount(|| {
            context_menu(
                button("Area"),
                vec![MenuItem::action("Save", |_| {}).shortcut("Ctrl+Shift+S")],
            )
        });
        let area = ui.button("Area").bounds().center();
        ui.right_click_at(area);
        assert!(ui.drawn_texts().contains(&"Strg+Umschalt+S"));
    }
}

#[test]
fn the_navigation_pane_is_one_tab_stop_driven_by_arrows_and_letters() {
    let page = signal(0usize);
    let mut ui = TestApp::builder().size(500, 300).mount(move || {
        vstack((
            navigation_view(
                page,
                vec![
                    nav_item("Home", button("inside")),
                    nav_item("Alarms", label("alarms")),
                    nav_item("Off", label("off")).enabled(false),
                    nav_item("Settings", label("settings")),
                ],
            )
            .frame_height(240.0),
            button("after"),
        ))
    });
    let press = |ui: &mut TestApp, key: Key| ui.press_key(key, Modifiers::empty());
    press(&mut ui, Key::Tab);
    press(&mut ui, Key::Down);
    assert_eq!(page.get(), 0, "moving does not open");
    press(&mut ui, Key::Enter);
    assert_eq!(page.get(), 1);
    press(&mut ui, Key::Down);
    press(&mut ui, Key::Space);
    assert_eq!(page.get(), 3, "skips the disabled one");
    press(&mut ui, Key::Home);
    press(&mut ui, Key::Enter);
    assert_eq!(page.get(), 0);
    press(&mut ui, Key::End);
    press(&mut ui, Key::Enter);
    assert_eq!(page.get(), 3);
    press(&mut ui, Key::Char('a'));
    press(&mut ui, Key::Enter);
    assert_eq!(page.get(), 1);
    // One stop: the next Tab has left the pane.
    press(&mut ui, Key::Tab);
    press(&mut ui, Key::Down);
    press(&mut ui, Key::Enter);
    assert_eq!(page.get(), 1);
    use sagui::core::accesskit::Role;
    ui.by_role(Role::Button)
        .name("Toggle navigation")
        .expect_visible();
    ui.by_role(Role::Link).name("Settings").click();
    assert_eq!(page.get(), 3);
}

#[test]
fn a_splitter_says_where_it_is_and_moves_on_request() {
    let ratio = signal(0.5);
    let mut ui = TestApp::builder()
        .size(401, 100)
        .mount(move || hsplitter(ratio, label("L"), label("R")));
    let divider = |ui: &TestApp| {
        let tree = ui.accessibility_tree();
        let (_, node) = tree
            .nodes
            .iter()
            .find(|(_, n)| n.role() == sagui::core::accesskit::Role::Splitter)
            .expect("no splitter")
            .clone();
        (
            node.numeric_value(),
            node.min_numeric_value(),
            node.max_numeric_value(),
        )
    };
    assert_eq!(divider(&ui), (Some(200.0), Some(60.0), Some(340.0)));
    ui.by_role(sagui::core::accesskit::Role::Splitter)
        .perform(sagui::core::accesskit::Action::Increment);
    assert_eq!(divider(&ui).0, Some(216.0));
    ui.press_key(Key::Tab, Modifiers::empty());
    ui.press_key(Key::Left, Modifiers::empty());
    assert_eq!(divider(&ui).0, Some(200.0));
    ui.assert_accessible();
}

#[test]
fn navigation_keys_survive_destinations_going_away() {
    let short = signal(false);
    let page = signal(0usize);
    let mut ui = TestApp::builder().size(500, 300).mount(move || {
        navigation_view(page, move || {
            let count = if short.get() { 2 } else { 5 };
            (0..count)
                .map(|i| nav_item(format!("Page {i}"), label("page")))
                .collect::<Vec<_>>()
        })
    });
    ui.press_key(Key::Tab, Modifiers::empty());
    ui.press_key(Key::End, Modifiers::empty());
    short.set(true);
    ui.press_key(Key::Up, Modifiers::empty());
    ui.press_key(Key::End, Modifiers::empty());
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(page.get(), 1);
}
