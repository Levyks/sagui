//! `theme_scope_with`: a theme made from the one around it.
#![cfg(feature = "headless")]

use sagui::core::color::Brush;
use sagui::core::geometry::Vec2;
use sagui::core::render::{RenderCommand, RenderList};
use sagui::core::tree::UiTree;
use sagui::headless::{Role, TestApp};
use sagui::prelude::*;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

const RED: Color = Color::rgb(200, 10, 10);

fn tall(t: Theme) -> Theme {
    t.configure(|t| t.button.height = 50.0)
}

fn square(t: Theme) -> Theme {
    t.configure(|t| t.button.radius = 0.0)
}

fn height(ui: &mut TestApp, name: &str) -> f64 {
    ui.by_role(Role::Button).name(name).bounds().height()
}

/// The colour the text `name` is drawn in.
fn ink(ui: &TestApp, name: &str) -> Color {
    ui.commands()
        .iter()
        .find_map(|c| match c {
            RenderCommand::DrawText { text, color, .. } if text.as_str() == name => Some(*color),
            _ => None,
        })
        .unwrap()
}

fn mount<V: View + 'static>(theme: Signal<Theme>, view: impl FnOnce() -> V) -> TestApp {
    let mut ui = TestApp::builder().size(500, 500).mount(view);
    ui = ui.bind_theme(theme);
    ui
}

#[test]
fn a_scope_of_a_size_follows_the_dark_window_and_each_change() {
    let window = signal(Theme::sagui().dark());
    let runs = Rc::new(Cell::new(0));
    let counted = runs.clone();
    let mut ui = mount(window, move || {
        vstack((
            theme_scope_with(
                move |t| {
                    counted.set(counted.get() + 1);
                    tall(t)
                },
                button("Inside"),
            ),
            button("Outside"),
        ))
    });
    assert_eq!(height(&mut ui, "Inside"), 50.0);
    assert_eq!(height(&mut ui, "Outside"), 32.0);
    assert_eq!(ink(&ui, "Inside"), ink(&ui, "Outside"));
    assert_eq!(ink(&ui, "Inside"), Theme::sagui().dark().colors.text);

    let before = runs.get();
    for _ in 0..5 {
        ui.pump_frame();
        ui.move_to(Point::new(10.0, 10.0));
        ui.move_to(Point::new(400.0, 400.0));
    }
    assert_eq!(runs.get(), before, "not on every frame");

    for theme in [
        Theme::sagui(),
        Theme::sagui().accent(Accent::Green),
        Theme::windows().dark(),
        Theme::sagui().density(Density::Touch),
    ] {
        window.set(theme);
        // One frame: the scope and the window change together.
        ui.pump_frame();
        assert_eq!(height(&mut ui, "Inside"), 50.0);
        assert_eq!(ink(&ui, "Inside"), theme.colors.text);
        assert_eq!(ink(&ui, "Outside"), theme.colors.text);
    }
}

#[test]
fn a_scope_follows_the_mode_of_the_system_and_the_signals_it_reads() {
    let tint = signal(false);
    let mut ui = TestApp::builder()
        .size(500, 500)
        .mount(move || {
            theme_scope_with(
                move |t: Theme| {
                    let text = if tint.get() { RED } else { t.colors.text };
                    t.configure(|t| t.colors.text = text)
                },
                label("Inside"),
            )
        })
        .theme_mode(ThemeMode::System);
    ui.set_system_dark(true);
    assert_eq!(ink(&ui, "Inside"), Theme::sagui().dark().colors.text);
    ui.set_system_dark(false);
    assert_eq!(ink(&ui, "Inside"), Theme::sagui().colors.text);
    tint.set(true);
    ui.pump_frame();
    assert_eq!(ink(&ui, "Inside"), RED);
}

#[test]
fn a_scope_can_choose_the_other_mode() {
    let window = signal(Theme::sagui().dark());
    let ui = mount(window, || {
        theme_scope_with(|t: Theme| t.light(), label("Inside"))
    });
    assert_eq!(ink(&ui, "Inside"), Theme::sagui().colors.text);
}

#[test]
fn scopes_nest_in_any_order() {
    let window = signal(Theme::sagui());
    let mut ui = mount(window, || {
        let red = || Theme::sagui().configure(|t| t.button.height = 40.0);
        vstack((
            // Two of a function, apart and on one view.
            theme_scope_with(tall, vstack((theme_scope_with(square, button("Apart")),))),
            theme_scope_with(tall, theme_scope_with(square, button("Direct"))),
            // A whole theme inside is itself.
            theme_scope_with(tall, theme_scope(red(), button("Whole inside"))),
            theme_scope_with(tall, vstack((theme_scope(red(), button("Whole within")),))),
            // A function inside a whole theme starts from it.
            theme_scope(red(), theme_scope_with(square, button("Function inside"))),
            theme_scope(
                red(),
                vstack((theme_scope_with(square, button("Function within")),)),
            ),
        ))
    });
    assert_eq!(height(&mut ui, "Apart"), 50.0);
    assert_eq!(height(&mut ui, "Direct"), 50.0);
    assert_eq!(height(&mut ui, "Whole inside"), 40.0);
    assert_eq!(height(&mut ui, "Whole within"), 40.0);
    assert_eq!(height(&mut ui, "Function inside"), 40.0);
    assert_eq!(height(&mut ui, "Function within"), 40.0);
    let squares = |ui: &TestApp| {
        ui.commands()
            .iter()
            .filter(|c| {
                matches!(c, RenderCommand::FillRoundedRect { rect, .. }
                    if rect.radii().top_left == 0.0 && rect.height() >= 30.0)
            })
            .count()
    };
    assert_eq!(squares(&ui), 4);
    window.set(Theme::sagui().dark());
    ui.pump_frame();
    assert_eq!(height(&mut ui, "Direct"), 50.0);
    assert_eq!(squares(&ui), 4);
}

#[test]
fn views_mounted_later_are_right_from_their_first_frame() {
    let window = signal(Theme::sagui().dark());
    let rows = signal(vec![1]);
    let mut ui = mount(window, move || {
        theme_scope_with(
            tall,
            vstack((for_each(
                move || rows.get(),
                |_, n| theme_scope_with(square, button(format!("Row {n}"))),
            ),)),
        )
    });
    rows.set(vec![1, 2]);
    ui.pump_frame();
    assert_eq!(height(&mut ui, "Row 2"), 50.0);
    assert_eq!(ink(&ui, "Row 2"), Theme::sagui().dark().colors.text);
    rows.set(vec![]);
    ui.pump_frame();
    window.set(Theme::sagui());
    ui.pump_frame();
}

#[test]
fn a_popup_from_inside_looks_as_it_does_from_a_whole_theme() {
    let open = |derived: bool| {
        let window = signal(Theme::sagui().dark());
        let mut ui = mount(window, move || {
            let anchor = context_menu(button("Area"), vec![MenuItem::action("Item", |_| {})]);
            if derived {
                theme_scope_with(tall, anchor).boxed()
            } else {
                theme_scope(tall(Theme::sagui().dark()), anchor).boxed()
            }
        });
        let at = ui.by_role(Role::Button).name("Area").bounds().center();
        ui.right_click_at(at);
        ui.pump_frame();
        assert!(ui.drawn_texts().contains(&"Item"));
        ui.commands()
            .iter()
            .map(|c| format!("{c:?}"))
            .collect::<Vec<_>>()
    };
    assert_eq!(open(true), open(false));
}

#[test]
fn the_text_size_of_the_user_is_applied_once() {
    let seen = Rc::new(Cell::new(0.0));
    let told = seen.clone();
    let mut tree = UiTree::new();
    let root = tree.mount(move |tree| {
        theme_scope_with(
            move |t: Theme| {
                told.set(t.typography.body.size);
                tall(t)
            },
            label("Inside"),
        )
        .build(tree)
    });
    tree.set_root(root);
    let usual = Theme::sagui().typography.body.size;
    let size = |tree: &mut UiTree| {
        tree.layout(Size::new(400.0, 300.0));
        let mut list = RenderList::new();
        tree.paint(&mut list);
        list.commands()
            .iter()
            .find_map(|c| match c {
                RenderCommand::DrawText { font_size, .. } => Some(font_size.to_owned()),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(size(&mut tree), f64::from(usual));
    tree.set_text_scale(1.5);
    assert_eq!(size(&mut tree), f64::from(usual * 1.5));
    assert_eq!(seen.get(), usual * 1.5);
}

// --- What opens from inside a scope ---

fn night() -> Theme {
    Theme::sagui().dark()
}

/// Whether something is filled with the surface of popups in `theme`.
fn raised(ui: &TestApp, theme: Theme) -> bool {
    ui.commands().iter().any(|c| {
        matches!(c, RenderCommand::FillRoundedRect { brush: Brush::Solid(color), .. }
            if *color == theme.colors.surface_raised)
    })
}

fn open_select(ui: &mut TestApp) {
    let at = ui.by_role(Role::ComboBox).bounds().center();
    ui.click_at(at);
    ui.pump_frame();
}

fn choices() -> impl View {
    select(signal(vec!["Ada".to_owned(), "Bob".to_owned()]), |s| {
        s.clone()
    })
    .label(|s| s)
}

#[test]
fn the_list_of_a_select_is_as_its_scope_and_follows_it() {
    let panel = signal(night());
    let mut ui = mount(signal(Theme::sagui()), move || {
        theme_scope(panel, choices())
    });
    open_select(&mut ui);
    assert!(raised(&ui, night()) && !raised(&ui, Theme::sagui()));
    assert_eq!(ink(&ui, "Bob"), night().colors.text);
    // Live, while it is open.
    panel.set(Theme::sagui());
    ui.pump_frame();
    assert_eq!(ink(&ui, "Bob"), Theme::sagui().colors.text);
}

#[test]
fn a_menu_and_its_submenu_are_as_their_scope() {
    let mut ui = mount(signal(Theme::sagui()), || {
        theme_scope_with(
            |t: Theme| t.dark(),
            context_menu(
                button("Area"),
                vec![MenuItem::submenu(
                    "More",
                    vec![MenuItem::action("Deep", |_| {})],
                )],
            ),
        )
    });
    let at = ui.button("Area").bounds().center();
    ui.right_click_at(at);
    ui.pump_frame();
    ui.press_key(Key::Down, Modifiers::empty());
    ui.press_key(Key::Right, Modifiers::empty());
    ui.pump_frame();
    assert_eq!(ink(&ui, "More"), night().colors.text);
    assert_eq!(ink(&ui, "Deep"), night().colors.text);
    assert!(!raised(&ui, Theme::sagui()));
}

#[test]
fn a_tooltip_is_as_the_scope_of_what_it_is_about() {
    let mut ui = mount(signal(Theme::sagui()), || {
        vstack((theme_scope(night(), button("Save").tooltip("Keeps it")),))
    });
    let at = ui.button("Save").bounds().center();
    ui.move_to(at);
    ui.advance_time(Duration::from_secs(1));
    ui.pump_frame();
    assert_eq!(ink(&ui, "Keeps it"), night().colors.text);
}

#[test]
fn a_dialog_belongs_to_the_window_and_what_opens_in_it_too() {
    let shown = signal(false);
    let mut ui = mount(signal(Theme::sagui()), move || {
        theme_scope(
            night(),
            bottom_sheet(shown, || vstack((label("Share"), choices()))),
        )
    });
    shown.set(true);
    ui.advance_time(Duration::from_secs(1));
    ui.pump_frame();
    assert_eq!(ink(&ui, "Share"), Theme::sagui().colors.text);
    open_select(&mut ui);
    assert_eq!(ink(&ui, "Bob"), Theme::sagui().colors.text);
}

#[test]
fn a_scope_in_the_content_of_a_popup_wins() {
    let window = signal(Theme::sagui());
    let mut ui = mount(window, || {
        theme_scope(
            night(),
            button("Open").on_click_with(|cx| {
                let at = Point::new(10.0, 80.0);
                cx.open_popup(at, theme_scope(Theme::sagui(), label("Own")));
                cx.open_popup(at + Vec2::new(0.0, 100.0), label("Plain"));
            }),
        )
    });
    ui.button("Open").click();
    ui.pump_frame();
    assert_eq!(ink(&ui, "Plain"), night().colors.text);
    let mut ui = mount(window, || {
        theme_scope(
            night(),
            button("Open").on_click_with(|cx| {
                let own = theme_scope(Theme::sagui(), label("Own"));
                cx.open_popup(Point::new(10.0, 80.0), own);
            }),
        )
    });
    ui.button("Open").click();
    ui.pump_frame();
    assert_eq!(ink(&ui, "Own"), Theme::sagui().colors.text);
    let mut ui = mount(window, || {
        theme_scope(
            night(),
            button("Open").on_click_with(|cx| {
                let radius = |t: Theme| t.configure(|t| t.colors.text = RED);
                let own = theme_scope_with(
                    move |t| if t.dark { radius(t) } else { t },
                    label("Derived"),
                );
                cx.open_popup(Point::new(10.0, 80.0), own);
            }),
        )
    });
    ui.button("Open").click();
    ui.pump_frame();
    assert_eq!(
        ink(&ui, "Derived"),
        RED,
        "it starts from the scope of the owner"
    );
}

#[test]
fn a_drag_preview_is_as_the_scope_of_what_is_dragged() {
    let mut ui = mount(signal(Theme::sagui()), || {
        theme_scope(night(), label("File").draggable(|| 1u32))
    });
    let from = ui.by_role(Role::Label).bounds().center();
    ui.press_at(from);
    ui.move_to(from + Vec2::new(60.0, 60.0));
    ui.pump_frame();
    assert!(raised(&ui, night()) && !raised(&ui, Theme::sagui()));
}
