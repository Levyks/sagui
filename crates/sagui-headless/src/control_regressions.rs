use super::*;
use sagui_core::{color::Brush, reactive::RwSignal, style::Theme, tree::NodeRef};
use sagui_widgets::*;

fn press(pos: Point) -> Event {
    Event::PointerDown {
        pos,
        button: MouseButton::Left,
        click_count: 1,
        modifiers: Modifiers::empty(),
    }
}
fn release(pos: Point) -> Event {
    Event::PointerUp {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::empty(),
    }
}

#[test]
fn only_matching_presses_activate_buttons() {
    let count = RwSignal::new(0);
    let mut ui = TestHarness::new(button("Click").on_click(move || count.update(|n| *n += 1)));
    let p = Point::new(20., 20.);
    ui.tree.dispatch_event(&release(p));
    ui.tree.dispatch_event(&press(p));
    ui.tree.dispatch_event(&Event::PointerCancel);
    ui.tree.dispatch_event(&release(p));
    ui.tree.dispatch_event(&press(p));
    ui.tree.dispatch_event(&release(Point::new(-10., 0.)));
    ui.tree
        .open_popup_at(Point::new(100., 100.), button("popup"));
    ui.click_at(p);
    assert!(!ui.has_open_popups());
    assert_eq!(count.get(), 0);
    ui.click_at(p);
    assert_eq!(count.get(), 1);
}

#[test]
fn disabled_child_occludes_its_parent_but_allows_scroll_and_tooltip() {
    let mut ui = TestHarness::new(window_drag_area(button("No").disabled(true)));
    ui.click_at(Point::new(10., 10.));
    assert!(ui.take_window_commands().is_empty());
    let id_ref = NodeRef::new();
    let mut ui = TestHarness::new(scroll_viewer(
        tooltip(
            button("No")
                .disabled(true)
                .frame_height(600.)
                .bind_ref(id_ref.clone()),
            "Disabled",
        )
        .delay(std::time::Duration::ZERO),
    ));
    let id = id_ref.id().unwrap();
    ui.move_to(Point::new(10., 10.));
    assert!(ui.has_open_popups());
    ui.wheel_at(Point::new(10., 10.), 0., -1.);
    assert!(ui.bounds_of(id).y0 < 0.);
    let clicks = RwSignal::new(0);
    let mut ui = TestHarness::new(
        tooltip(button("OK").on_click(move || clicks.set(1)), "Help")
            .delay(std::time::Duration::ZERO),
    );
    ui.click_at(Point::new(10., 10.));
    assert_eq!(clicks.get(), 1);
}

#[test]
fn hidden_focus_and_cancelled_capture_cannot_edit_or_activate() {
    let visible = RwSignal::new(true);
    let value = RwSignal::new(String::new());
    let clicks = RwSignal::new(0);
    let mut ui = TestHarness::new(vstack((
        show(visible, text_box(value)),
        button("Below").on_click(move || clicks.set(1)),
    )));
    let p = Point::new(5., 5.);
    ui.tree.dispatch_event(&press(p));
    assert!(ui.focused().is_some());
    visible.set(false);
    ui.tree.dispatch_event(&release(p));
    ui.tree
        .dispatch_event(&Event::Ime(sagui_core::event::ImeEvent::Commit(
            "hidden".into(),
        )));
    ui.type_text("hidden");
    assert!(ui.focused().is_none());
    assert!(value.get().is_empty());
    assert_eq!(clicks.get(), 0);
}

#[test]
fn double_click_dispatches_two_complete_clicks() {
    let count = RwSignal::new(0);
    let mut ui = TestHarness::new(button("Hit").on_click(move || count.update(|n| *n += 1)));
    ui.double_click_at(Point::new(10., 10.));
    assert_eq!(count.get(), 2);
}

#[cfg(feature = "a11y")]
#[test]
fn mixed_state_is_exposed_and_disabled_actions_are_ignored() {
    use sagui_core::accesskit::{Action, ActionRequest, Role, Toggled, TreeId};
    let mixed = RwSignal::new(true);
    let checked = RwSignal::new(false);
    let disabled = RwSignal::new(false);
    let mut ui = TestHarness::new(
        checkbox("All", checked)
            .indeterminate(mixed)
            .disabled(disabled),
    );
    let state = |ui: &TestHarness| {
        ui.accessibility_tree()
            .nodes
            .into_iter()
            .find(|(_, n)| n.role() == Role::CheckBox)
            .unwrap()
    };
    assert_eq!(state(&ui).1.toggled(), Some(Toggled::Mixed));
    mixed.set(false);
    ui.pump_frame();
    assert_eq!(state(&ui).1.toggled(), Some(Toggled::False));
    ui.click_at(Point::new(10., 10.));
    assert_eq!(state(&ui).1.toggled(), Some(Toggled::True));
    ui.press_key(Key::Space, Modifiers::empty());
    assert!(!checked.get());
    let activate = |ui: &mut TestHarness| {
        ui.perform_accessibility_action(ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node: state(ui).0,
            data: None,
        })
    };
    activate(&mut ui);
    assert!(checked.get());
    disabled.set(true);
    ui.pump_frame();
    activate(&mut ui);
    assert!(checked.get());
}

#[test]
fn dark_tracks_do_not_disappear_inside_cards() {
    let t = Theme::sagui().dark();
    assert_ne!(t.colors.surface, t.colors.track);
    for value in [0., 0.5, 1.] {
        let controls = || {
            vstack((
                slider(RwSignal::new(value), 0., 1.),
                progress_bar(value * 100.),
            ))
        };
        let ui =
            TestHarness::new(vstack((controls(), card(controls())))).bind_theme(RwSignal::new(t));
        assert_eq!(ui.commands().iter().filter(|c|matches!(c,RenderCommand::FillRoundedRect{brush:Brush::Solid(color),..} if color==&t.colors.track)).count(),4);
    }
}

#[test]
fn changing_extent_repaints_scroll_thumb_without_resizing_viewport() {
    let height = RwSignal::new(600.);
    let ui = TestHarness::new(scroll_viewer(label("content").frame_height(height)));
    let mut ui = ui;
    let thumb = |ui: &TestHarness| {
        ui.commands()
            .iter()
            .find_map(|cmd| match cmd {
                RenderCommand::FillRoundedRect {
                    rect,
                    brush: Brush::Solid(color),
                } if *color == Theme::sagui().colors.scrollbar => Some(rect.rect().height()),
                _ => None,
            })
            .unwrap()
    };
    let before = thumb(&ui);
    height.set(1200.);
    ui.pump_frame();
    assert!(thumb(&ui) < before);
}

#[test]
fn tabs_follow_their_placement_and_skip_disabled_entries() {
    for placement in [
        TabPlacement::Top,
        TabPlacement::Bottom,
        TabPlacement::Left,
        TabPlacement::Right,
    ] {
        let active = RwSignal::new(0);
        let mut ui = TestHarness::new(
            tab_control(
                active,
                vec![
                    tab_item("A", label("first")),
                    tab_item("B", label("second")).enabled(false),
                    tab_item("C", label("third")),
                ],
            )
            .placement(placement)
            .closable(true),
        );
        let strip = ui
            .commands()
            .iter()
            .find_map(|c| match c {
                RenderCommand::FillRect {
                    rect,
                    brush: Brush::Solid(color),
                } if *color == Theme::sagui().colors.hairline => Some(*rect),
                _ => None,
            })
            .unwrap();
        let horizontal = matches!(placement, TabPlacement::Top | TabPlacement::Bottom);
        match placement {
            TabPlacement::Top => assert_eq!(strip.y1, 36.),
            TabPlacement::Bottom => assert_eq!(strip.y0, 264.),
            TabPlacement::Left => assert_eq!(strip.x1, 128.),
            TabPlacement::Right => assert_eq!(strip.x0, 272.),
            _ => panic!("untested placement {placement:?}"),
        }
        ui.press_key(Key::Tab, Modifiers::empty());
        ui.press_key(
            if horizontal { Key::Right } else { Key::Down },
            Modifiers::empty(),
        );
        assert_eq!(active.get(), 2);
        let first = ui
            .commands()
            .iter()
            .find_map(|c| match c {
                RenderCommand::DrawText { text, origin, .. } if text == "A" => Some(*origin),
                _ => None,
            })
            .unwrap();
        ui.click_at(Point::new(first.x + 1., first.y + 2.));
        assert_eq!(active.get(), 0);
    }
}
