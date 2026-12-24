//! Right never runs a menu item: it opens a submenu, and in a menu of a menu bar
//! it otherwise moves along the bar.
#![cfg(feature = "headless")]

use sagui::core::{event::Event, render::RenderCommand};
use sagui::headless::TestApp;
use sagui::prelude::*;

type Picked = Signal<Vec<&'static str>>;

fn item(picked: Picked, name: &'static str) -> MenuItem {
    MenuItem::action(name, move |_: &mut Cx<'_>| picked.update(|p| p.push(name)))
}

/// An ordinary item and a submenu.
fn items(picked: Picked) -> Vec<MenuItem> {
    let sub = vec![item(picked, "Deep")];
    vec![item(picked, "Open"), MenuItem::submenu("More", sub)]
}

fn app<V: View>(view: impl FnOnce() -> V + 'static) -> TestApp {
    TestApp::builder().size(600, 500).mount(view)
}

fn press(ui: &mut TestApp, keys: &[Key]) {
    for &key in keys {
        ui.press_key(key, Modifiers::empty());
    }
}

fn shows(ui: &TestApp, text: &str) -> bool {
    ui.drawn_texts().contains(&text)
}

fn click_text(ui: &mut TestApp, text: &str) {
    let at = ui.by_text(text).bounds().center();
    ui.click_at(at);
}

/// With the menu of `items` open and nothing highlighted.
fn right_in_a_popup_menu(ui: &mut TestApp, picked: Picked, open: &dyn Fn(&mut TestApp)) {
    for activate in [Key::Enter, Key::Space] {
        picked.set(Vec::new());
        open(ui);
        press(ui, &[Key::Down, Key::Right]);
        assert!(picked.get().is_empty(), "Right ran {:?}", picked.get());
        assert!(shows(ui, "Open"), "the menu stays");
        press(ui, &[activate]);
        assert_eq!(picked.get(), ["Open"]);
    }
    picked.set(Vec::new());
    open(ui);
    press(ui, &[Key::Down, Key::Down, Key::Right]);
    assert!(shows(ui, "Deep"), "Right opens a submenu");
    press(ui, &[Key::Down, Key::Right]);
    assert!(picked.get().is_empty() && shows(ui, "Deep"));
    press(ui, &[Key::Left]);
    assert!(!shows(ui, "Deep") && shows(ui, "Open"), "one level");
    press(ui, &[Key::Escape]);
}

#[test]
fn drop_down_buttons() {
    let picked = signal(Vec::new());
    let mut ui = app(move || col![drop_down_button("File", items(picked))]);
    right_in_a_popup_menu(&mut ui, picked, &|ui| click_text(ui, "File"));
}

#[test]
fn split_buttons() {
    let picked = signal(Vec::new());
    let mut ui = app(move || col![split_button("Save", |_| {}, items(picked))]);
    right_in_a_popup_menu(&mut ui, picked, &|ui| {
        // The chevron is at the right end.
        let label = ui.button("Save").bounds();
        ui.click_at(Point::new(label.x1 - 8.0, label.center().y));
    });
}

#[test]
fn context_menus() {
    let picked = signal(Vec::new());
    let mut ui = app(move || col![context_menu(label("Target"), items(picked))]);
    right_in_a_popup_menu(&mut ui, picked, &|ui| {
        let at = ui.by_text("Target").bounds().center();
        ui.right_click_at(at);
    });
}

#[test]
fn menus_of_a_tool_bar() {
    let picked = signal(Vec::new());
    let value = signal(String::new());
    let mut ui = app(move || {
        col![
            text_input(value).label("Field"),
            tool_bar((drop_down_button("File", items(picked)),)),
        ]
    });
    ui.input("Field").click();
    right_in_a_popup_menu(&mut ui, picked, &|ui| click_text(ui, "File"));
    assert_eq!(value.get(), "");
}

#[test]
fn the_overflow_menu_of_tabs() {
    let selected = signal(0usize);
    let names: Vec<String> = (0..20).map(|i| format!("Tab number {i}")).collect();
    let mut ui = app(move || {
        let tabs: Vec<_> = names
            .iter()
            .map(|n| tab_item(n.clone(), label("body")))
            .collect();
        col![tab_control(selected, tabs)]
    });
    ui.button("More").click();
    press(&mut ui, &[Key::Down, Key::Right]);
    assert_eq!(selected.get(), 0, "Right chose a tab");
    press(&mut ui, &[Key::Enter]);
    assert_ne!(selected.get(), 0);
}

fn bar(picked: Picked) -> impl View {
    let edit = vec![item(picked, "Cut")];
    menu_bar(vec![("File", items(picked)), ("Edit", edit)])
}

#[test]
fn right_on_an_item_of_a_menu_bar_goes_to_the_next_menu() {
    let picked = signal(Vec::new());
    let mut ui = app(move || col![bar(picked)]);
    click_text(&mut ui, "File");
    press(&mut ui, &[Key::Down, Key::Right]);
    assert!(picked.get().is_empty(), "Right ran {:?}", picked.get());
    assert!(shows(&ui, "Cut") && !shows(&ui, "Open"));
    press(&mut ui, &[Key::Down, Key::Left]);
    assert!(shows(&ui, "Open") && !shows(&ui, "Cut") && picked.get().is_empty());
    press(&mut ui, &[Key::Down, Key::Space]);
    assert_eq!(picked.get(), ["Open"]);
}

#[test]
fn a_submenu_of_a_menu_bar() {
    let picked = signal(Vec::new());
    let value = signal(String::new());
    let mut ui = app(move || col![text_input(value).label("Field"), bar(picked)]);
    ui.input("Field").click();
    click_text(&mut ui, "File");
    press(&mut ui, &[Key::Down, Key::Down, Key::Right]);
    assert!(shows(&ui, "Deep"));
    press(&mut ui, &[Key::Down, Key::Left]);
    assert!(!shows(&ui, "Deep") && shows(&ui, "Open"), "one level");
    press(&mut ui, &[Key::Right, Key::Down, Key::Right]);
    assert!(picked.get().is_empty(), "Right ran {:?}", picked.get());
    assert!(shows(&ui, "Cut") && !shows(&ui, "Deep") && !shows(&ui, "Open"));
}

/// The titles of the bar that are painted as pointed at or open.
fn lit(ui: &mut TestApp) -> Vec<&'static str> {
    let hover = Theme::sagui().colors.hover;
    let filled: Vec<Rect> = ui
        .commands()
        .iter()
        .filter_map(|command| match command {
            RenderCommand::FillRoundedRect { rect, brush } if *brush == hover.into() => {
                Some(rect.rect())
            }
            _ => None,
        })
        .collect();
    ["File", "Edit"]
        .into_iter()
        .filter(|title| {
            let at = ui.by_text(title).bounds().center();
            filled.iter().any(|rect| rect.contains(at))
        })
        .collect()
}

#[test]
fn the_bar_lights_the_open_menu_or_the_title_under_the_pointer() {
    let picked = signal(Vec::new());
    let mut ui = app(move || col![bar(picked)]);
    let title = |ui: &mut TestApp, text| ui.by_text(text).bounds().center();
    let point = |ui: &mut TestApp, pos| {
        ui.dispatch(Event::PointerMove {
            pos,
            modifiers: Modifiers::empty(),
        });
    };
    let at = title(&mut ui, "Edit");
    point(&mut ui, at);
    assert_eq!(lit(&mut ui), ["Edit"]);
    point(&mut ui, Point::new(300., 400.));
    assert!(
        lit(&mut ui).is_empty(),
        "the pointer left: {:?}",
        lit(&mut ui)
    );

    click_text(&mut ui, "File");
    assert_eq!(lit(&mut ui), ["File"]);
    press(&mut ui, &[Key::Right]);
    assert_eq!(
        lit(&mut ui),
        ["Edit"],
        "the open one, not the one pointed at"
    );
    press(&mut ui, &[Key::Escape]);
    point(&mut ui, Point::new(300., 400.));
    assert!(lit(&mut ui).is_empty(), "closed: {:?}", lit(&mut ui));
}

#[test]
fn with_a_menu_open_the_pointer_opens_the_next_one() {
    let picked = signal(Vec::new());
    let mut ui = app(move || col![bar(picked)]);
    let edit = ui.by_text("Edit").bounds().center();
    click_text(&mut ui, "File");
    ui.dispatch(Event::PointerMove {
        pos: edit,
        modifiers: Modifiers::empty(),
    });
    assert!(shows(&ui, "Cut") && !shows(&ui, "Open"));
    assert_eq!(lit(&mut ui), ["Edit"]);
}
