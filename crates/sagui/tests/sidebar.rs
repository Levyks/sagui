//! Sections, header, footer and scrolling of `navigation_view`.
#![cfg(feature = "headless")]

use sagui::headless::{Role, TestApp};
use sagui::prelude::*;
use sagui::widgets::NavigationView;
use std::time::Duration;

const NONE: Modifiers = Modifiers::empty();

fn page(name: &str) -> NavItem {
    nav_item(name, label(format!("{name} page")))
}

/// Home, a section of two, a section of one, and Settings in the footer.
fn acme_nav(at: RwSignal<usize>) -> NavigationView {
    let mut items = vec![page("Home")];
    items.extend(nav_section("Data", [page("Meters"), page("Messages")]));
    items.extend(nav_section("System", [page("Lines")]));
    navigation_view(at, items)
        .header(|folded| either(move || folded.get(), label("A"), label("Acme")))
        .footer_items(vec![page("Settings")])
        .footer(|folded| either(move || folded.get(), label("on"), button("Reconnect")))
}

fn app(width: f64, height: f64, view: impl View + 'static) -> TestApp {
    TestApp::builder()
        .size(width as u32, height as u32)
        .reduced_motion(true)
        .mount(move || view)
}

fn shows(ui: &TestApp, text: &str) -> bool {
    ui.drawn_texts().contains(&text)
}

fn centre(ui: &mut TestApp, name: &str) -> Point {
    ui.by_role(Role::Link).name(name).center()
}

/// The name of the node with the focus, or of the highlighted part of it.
fn current(ui: &TestApp) -> String {
    let tree = ui.accessibility_tree();
    let node = tree.nodes.iter().find(|(id, _)| *id == tree.focus);
    let label = node.and_then(|(_, node)| node.label());
    label.unwrap_or_default().to_owned()
}

#[test]
fn the_parts_are_in_order_and_indices_count_items_only() {
    let at = signal(0);
    let mut ui = app(1200.0, 700.0, acme_nav(at));
    for text in ["Acme", "Data", "System", "Home page"] {
        assert!(shows(&ui, text), "{text}: {}", ui.dump());
    }
    let home = centre(&mut ui, "Home");
    let meters = centre(&mut ui, "Meters");
    let messages = centre(&mut ui, "Messages");
    let lines = centre(&mut ui, "Lines");
    let settings = centre(&mut ui, "Settings");
    let reconnect = ui.button("Reconnect").center();
    assert!(meters.y - home.y > messages.y - meters.y + 10.0, "a title");
    assert!(lines.y > messages.y && settings.y > 550.0);
    assert!(reconnect.y > settings.y);
    ui.click_at(lines);
    assert_eq!(at.get(), 3);
    assert!(shows(&ui, "Lines page"));
    ui.click_at(settings);
    assert_eq!(at.get(), 4);
    ui.expect_no_overflow();
    ui.assert_accessible();
}

#[test]
fn a_title_is_nearer_to_the_rows_it_names() {
    let mut ui = app(1200.0, 700.0, acme_nav(signal(0)));
    let title = |ui: &TestApp, name: &str| {
        let runs = ui.text_runs();
        let run = runs.iter().find(|run| run.text == name);
        run.expect("a title").bounds.center().y
    };
    for (before, name, after) in [("Home", "Data", "Meters"), ("Messages", "System", "Lines")] {
        let at = title(&ui, name);
        let (above, below) = (centre(&mut ui, before).y, centre(&mut ui, after).y);
        assert!(
            at - above > below - at + 8.0,
            "{name}: {above} {at} {below}"
        );
    }

    // With nothing above, it takes no more room than it needs.
    let top = |header: bool| {
        let items = nav_section("Data", [page("Meters")]).into_iter();
        let view = navigation_view(signal(0), items.collect::<Vec<_>>());
        let mut ui = if header {
            app(1200.0, 700.0, view.header(|_| label("Acme")))
        } else {
            app(1200.0, 700.0, view)
        };
        let row = centre(&mut ui, "Meters").y;
        row - title(&ui, "Data")
    };
    assert_eq!(top(false), top(true), "the title is as near to its row");
}

#[test]
fn sections_are_named_groups() {
    let ui = app(1200.0, 700.0, acme_nav(signal(0)));
    let tree = ui.accessibility_tree();
    let named = |role: Role, name: &str| {
        let found = tree
            .nodes
            .iter()
            .find(|(_, n)| n.role() == role && n.label() == Some(name));
        found.unwrap_or_else(|| panic!("no {name}: {}", ui.dump()))
    };
    let data = &named(Role::Group, "Data").1;
    let meters = named(Role::Link, "Meters").0;
    let home = named(Role::Link, "Home").0;
    assert!(data.children().contains(&meters));
    assert!(!data.children().contains(&home));
}

#[test]
fn keys_go_through_sections_into_the_footer() {
    let at = signal(0);
    let mut ui = app(1200.0, 700.0, acme_nav(at));
    ui.press_key(Key::Tab, NONE);
    assert_eq!(current(&ui), "Home");
    ui.press_key(Key::End, NONE);
    assert_eq!(current(&ui), "Settings");
    ui.press_key(Key::Up, NONE);
    assert_eq!(current(&ui), "Lines");
    ui.press_key(Key::Char('s'), NONE);
    assert_eq!(current(&ui), "Settings");
    ui.press_key(Key::Enter, NONE);
    assert_eq!(at.get(), 4);
    ui.press_key(Key::Home, NONE);
    assert_eq!(current(&ui), "Home");
}

#[test]
fn folding_keeps_the_rows_in_place_and_names_them_on_hover() {
    let mut ui = app(1200.0, 700.0, acme_nav(signal(0)));
    let meters = centre(&mut ui, "Meters");
    ui.button("Toggle navigation").click();
    assert!(!shows(&ui, "Data") && !shows(&ui, "Acme"));
    assert!(shows(&ui, "A") && shows(&ui, "on"), "{}", ui.dump());
    let folded = centre(&mut ui, "Meters");
    assert_eq!(folded.y, meters.y, "the title became a gap");

    assert!(!shows(&ui, "Meters"));
    ui.move_to(folded);
    ui.advance_time(Duration::from_millis(600));
    assert!(shows(&ui, "Meters"), "{}", ui.dump());
    ui.move_to(Point::new(900.0, 300.0));
    ui.pump_frame();
    assert!(!shows(&ui, "Meters"));
    // The keyboard names the highlighted one too.
    ui.press_key(Key::Down, NONE);
    ui.advance_time(Duration::from_millis(600));
    assert!(ui.drawn_texts().contains(&"Home"), "{}", ui.dump());
}

#[test]
fn a_compact_width_sizes_the_folded_pane() {
    let left = |width: Option<f64>| {
        let view =
            navigation_view(signal(0), vec![nav_item("Home", button("Page"))]).collapsed(true);
        let view = match width {
            Some(width) => view.compact_width(width),
            None => view,
        };
        app(1200.0, 400.0, view).button("Page").bounds().x0
    };
    assert_eq!(left(Some(100.0)) - left(Some(60.0)), 40.0);
    assert!(left(None) < left(Some(100.0)));
}

#[test]
fn many_items_scroll_between_the_header_and_the_footer() {
    let at = signal(0);
    let items: Vec<NavItem> = (0..30).map(|i| page(&format!("Place {i}"))).collect();
    let view = navigation_view(at, items)
        .header(|_| label("Logo"))
        .footer_items(vec![page("Settings")])
        .footer(|_| label("Online"));
    let mut ui = app(1200.0, 400.0, view);
    let settings = centre(&mut ui, "Settings");
    assert!(shows(&ui, "Logo") && shows(&ui, "Online") && shows(&ui, "Place 0"));
    let first = centre(&mut ui, "Place 0");

    ui.wheel_at(first, 0.0, -5.0);
    ui.pump_frame();
    assert!(centre(&mut ui, "Place 8").y < settings.y);
    assert_eq!(centre(&mut ui, "Settings"), settings, "the footer stays");
    ui.click_at(first);
    assert!(at.get() > 0, "another row is there now");
    ui.wheel_at(first, 0.0, 50.0);
    ui.pump_frame();
    assert_eq!(centre(&mut ui, "Place 0"), first);

    // The keyboard brings the row into sight.
    ui.press_key(Key::Home, NONE);
    for _ in 0..29 {
        ui.press_key(Key::Down, NONE);
    }
    let last = centre(&mut ui, "Place 29");
    assert!(last.y < settings.y && last.y > first.y, "{last:?}");
    ui.click_at(last);
    assert_eq!(at.get(), 29);
    // As does a page chosen from code.
    at.set(0);
    ui.pump_frame();
    assert_eq!(centre(&mut ui, "Place 0"), first);
    ui.expect_no_overflow();
}

#[test]
fn sections_and_footer_items_change_live() {
    let at = signal(0);
    let extra = signal(false);
    let title = signal("Data".to_string());
    let factory =
        |name: &'static str| nav_factory_item(name, name, move |tree| label(name).build(tree));
    let items = move || {
        let mut items = vec![factory("Home")];
        if extra.get() {
            items.extend(nav_section(title, [factory("Meters")]));
        }
        items
    };
    let footer = move || vec![factory("Settings")];
    let mut ui = app(
        1200.0,
        500.0,
        navigation_view(at, items).footer_items(footer),
    );
    at.set(1);
    ui.pump_frame();
    assert!(!shows(&ui, "Data"));
    extra.set(true);
    ui.pump_frame();
    assert!(shows(&ui, "Data") && shows(&ui, "Meters"), "{}", ui.dump());
    assert_eq!(at.get(), 2, "the selection follows Settings");
    title.set("Records".into());
    ui.pump_frame();
    assert!(shows(&ui, "Records"));
}

#[test]
fn a_badge_takes_its_tone() {
    let tone = signal(BadgeTone::Warning);
    let item = nav_item("Queue", label("")).badge("7").badge_tone(tone);
    let mut ui = app(1200.0, 400.0, navigation_view(signal(0), vec![item]));
    let drawn = |ui: &TestApp| format!("{:?}", ui.commands());
    let warning = drawn(&ui);
    tone.set(BadgeTone::Danger);
    ui.pump_frame();
    assert_ne!(drawn(&ui), warning);
    let tree = ui.accessibility_tree();
    let mut links = tree
        .nodes
        .iter()
        .filter(|(_, n)| n.label() == Some("Queue"));
    assert_eq!(links.next().and_then(|(_, n)| n.description()), Some("7"));
}

#[test]
fn an_open_pane_keeps_its_header_and_footer_in_use() {
    let at = signal(0);
    let pressed = signal(0);
    let view = navigation_view(at, vec![page("Home"), page("Lines")])
        .header(move |_| button("Search").on_click(move || pressed.update(|n| *n += 1)))
        .footer(|_| label("Online"))
        .display_mode(PaneDisplayMode::Auto);
    let mut ui = app(420.0, 600.0, view);
    assert!(!ui.dump().contains("Search") && !shows(&ui, "Online"));
    ui.button("Toggle navigation").click();
    assert!(shows(&ui, "Online"));
    ui.button("Search").click();
    assert_eq!(pressed.get(), 1);
    assert!(ui.dump().contains("Lines"), "still open: {}", ui.dump());
    ui.press_key(Key::Escape, NONE);
    assert!(!ui.dump().contains("Lines"), "{}", ui.dump());
    assert!(!shows(&ui, "Online"));
}

#[test]
fn a_medium_pane_tells_the_header_when_it_opens() {
    let view = navigation_view(signal(0), vec![page("Home")])
        .header(|folded| either(move || folded.get(), label("A"), label("Acme")))
        .display_mode(PaneDisplayMode::Auto);
    let mut ui = app(800.0, 500.0, view);
    assert!(shows(&ui, "A") && !shows(&ui, "Acme"));
    ui.button("Toggle navigation").click();
    assert!(shows(&ui, "Acme"), "{}", ui.dump());
}

#[test]
fn the_bar_has_the_footer_items_and_no_parts() {
    let at = signal(0);
    let view = acme_nav(at)
        .display_mode(PaneDisplayMode::Auto)
        .bottom_bar();
    let mut ui = app(420.0, 700.0, view);
    assert!(!shows(&ui, "Acme") && !shows(&ui, "Data"));
    // Five destinations: all of them are on the bar.
    let settings = centre(&mut ui, "Settings");
    assert!(settings.y > 640.0);
    ui.click_at(settings);
    assert_eq!(at.get(), 4);
}

#[test]
fn every_mode_fits_at_both_presets_of_size_and_scale() {
    let modes = [
        PaneDisplayMode::Left,
        PaneDisplayMode::LeftCompact,
        PaneDisplayMode::LeftMinimal,
        PaneDisplayMode::Auto,
    ];
    for mode in modes {
        for width in [420.0, 800.0, 1200.0] {
            for scale in [1.0, 2.0] {
                let ui = TestApp::builder()
                    .size(width as u32, 600)
                    .scale(scale)
                    .mount(move || acme_nav(signal(0)).display_mode(mode));
                ui.expect_no_overflow();
                ui.assert_accessible();
            }
        }
    }
}

#[test]
fn a_header_beside_the_button_saves_its_row() {
    let open = |beside: bool, folded: bool| {
        let view = acme_nav(signal(0)).collapsed(folded);
        let view = if beside {
            view.header_beside_button()
        } else {
            view
        };
        app(1200.0, 700.0, view)
    };
    let (mut under, mut ui) = (open(false, false), open(true, false));
    let button = ui.button("Toggle navigation").bounds();
    let name = ui.by_text("Acme").bounds();
    assert!(name.x0 >= button.x1, "{name:?} {button:?}");
    assert!((name.center().y - button.center().y).abs() < 1.0);
    assert!(centre(&mut ui, "Home").y < centre(&mut under, "Home").y - 15.0);
    // A press on the name is not one on the button.
    ui.click_at(name.center());
    assert!(shows(&ui, "Acme"));
    ui.expect_no_overflow();

    // Folded there is no room beside the button, which stays where it was.
    ui.button("Toggle navigation").click();
    assert!(shows(&ui, "A") && !shows(&ui, "Acme"));
    assert!((ui.button("Toggle navigation").bounds().x0 - button.x0).abs() < 1.0);
    let (mut under, mut ui) = (open(false, true), open(true, true));
    assert_eq!(centre(&mut ui, "Home"), centre(&mut under, "Home"));
}

#[test]
fn the_pane_button_is_marked_beside_the_header_and_not_over_it() {
    use sagui_core::render::RenderCommand;
    // How far to the right anything around the middle of the button goes, but for the
    // surfaces of the pane and the window.
    let marked = |ui: &TestApp, at: Point| {
        let commands = ui.commands().iter();
        let rects = commands.filter_map(|command| match command {
            RenderCommand::FillRoundedRect { rect, .. }
            | RenderCommand::StrokeRoundedRect { rect, .. } => Some(rect.rect()),
            _ => None,
        });
        let around = rects.filter(|rect| rect.contains(at));
        around.map(|rect| rect.x1).reduce(f64::max)
    };
    for (width, compact) in [(1200.0, None), (1200.0, Some(64.0)), (420.0, None)] {
        let view = acme_nav(signal(0))
            .display_mode(PaneDisplayMode::Auto)
            .header_beside_button();
        let view = match compact {
            Some(width) => view.compact_width(width),
            None => view,
        };
        let mut ui = app(width, 700.0, view);
        if width < 1000.0 {
            // The pane opens over the page.
            ui.button("Toggle navigation").click();
        }
        let name = ui.by_text("Acme").bounds();
        let button = ui.button("Toggle navigation").center();
        ui.move_to(button);
        ui.pump_frame();
        let hovered = marked(&ui, button).expect("a highlight");
        assert!(
            hovered <= name.x0,
            "{width} {compact:?}: {hovered} {name:?}"
        );

        ui.move_to(Point::new(width - 10.0, 690.0));
        if width > 1000.0 {
            // The click above gave it the focus already.
            ui.press_key(Key::Tab, NONE);
        }
        ui.press_key(Key::Home, NONE);
        ui.press_key(Key::Up, NONE);
        ui.pump_frame();
        assert_eq!(current(&ui), "Toggle navigation");
        let ring = marked(&ui, button).expect("a ring");
        assert!(
            ring <= name.x0 + 0.5,
            "{width} {compact:?}: {ring} {name:?}"
        );
    }
}
