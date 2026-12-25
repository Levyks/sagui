//! `theme_scope_with`: a theme made from the one around it.
#![cfg(feature = "headless")]

use sagui::core::render::{RenderCommand, RenderList};
use sagui::core::tree::UiTree;
use sagui::headless::{Role, TestApp};
use sagui::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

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
