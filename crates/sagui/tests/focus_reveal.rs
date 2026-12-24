//! Focus moved by keyboard or by assistive technology is scrolled into view.
#![cfg(feature = "headless")]
use sagui::core::accesskit::{Action, ActionRequest, TreeId};
use sagui::headless::TestApp;
use sagui::prelude::*;

fn app<V: View + 'static>(f: impl FnOnce() -> V + 'static) -> TestApp {
    let mut ui = TestApp::builder().size(300, 200).mount(f);
    ui.run_until_idle();
    ui
}

fn buttons(prefix: &'static str, count: usize) -> impl View {
    for_each((0..count).collect::<Vec<_>>(), move |_, i| {
        button(format!("{prefix} {i}")).frame_height(32)
    })
    .spacing(4)
}

fn tab(ui: &mut TestApp) {
    ui.press_key(Key::Tab, Modifiers::empty());
    ui.run_until_idle();
}

fn shift_tab(ui: &mut TestApp) {
    ui.press_key(Key::Tab, Modifiers::SHIFT);
    ui.run_until_idle();
}

#[track_caller]
fn expect_shown(ui: &mut TestApp, name: &str) {
    ui.button(name).expect_focused();
    let node = ui.button(name).resolve();
    assert_eq!(node.visible_bounds(), node.bounds, "{name} is cut off");
}

#[test]
fn tab_and_shift_tab_reveal_each_control() {
    let handle = scroll_handle();
    let mut ui = app(move || scroll(buttons("b", 20)).scroll_handle(handle));
    for i in 0..20 {
        tab(&mut ui);
        expect_shown(&mut ui, &format!("b {i}"));
        if i < 4 {
            assert_eq!(handle.offset(), Point::ZERO, "it was already visible");
        }
    }
    for i in (0..19).rev() {
        shift_tab(&mut ui);
        expect_shown(&mut ui, &format!("b {i}"));
    }
}

#[test]
fn every_scroll_area_around_the_control_reveals_it() {
    let outer = scroll_handle();
    let inner = scroll_handle();
    let mut ui = app(move || {
        scroll(vstack((
            spacer().frame_height(400),
            scroll(buttons("in", 12))
                .scroll_handle(inner)
                .frame_height(120),
            spacer().frame_height(400),
        )))
        .scroll_handle(outer)
    });
    for i in 0..12 {
        tab(&mut ui);
        expect_shown(&mut ui, &format!("in {i}"));
    }
    assert!(outer.offset().y > 0.0 && inner.offset().y > 0.0);
}

#[test]
fn a_horizontal_scroll_area_reveals_sideways() {
    let mut ui = app(|| {
        scroll(hstack((
            button("first").frame_width(200),
            button("second").frame_width(200),
            button("third").frame_width(200),
        )))
        .horizontal()
    });
    for name in ["first", "second", "third"] {
        tab(&mut ui);
        expect_shown(&mut ui, name);
    }
    shift_tab(&mut ui);
    expect_shown(&mut ui, "second");
}

#[test]
fn a_dialog_reveals_its_controls() {
    let open = signal(true);
    let mut ui = app(move || dialog(open, || scroll(buttons("d", 10)).frame_height(90)));
    for _ in 0..10 {
        tab(&mut ui);
    }
    for i in 0..10 {
        let name = format!("d {i}");
        for _ in 0..16 {
            if ui.focused() == Some(ui.button(&name).resolve().owner) {
                break;
            }
            tab(&mut ui);
        }
        expect_shown(&mut ui, &name);
    }
}

#[test]
fn pointer_focus_does_not_scroll() {
    let handle = scroll_handle();
    let mut ui = app(move || scroll(buttons("b", 20)).scroll_handle(handle));
    let cut = ui.button("b 5").resolve();
    assert!(cut.visible_bounds().height() < cut.bounds.height());
    ui.click_at(cut.visible_bounds().center());
    ui.run_until_idle();
    ui.button("b 5").expect_focused();
    assert_eq!(handle.offset(), Point::ZERO);
}

#[test]
fn a_control_taller_than_the_view_shows_its_top() {
    let handle = scroll_handle();
    let mut ui = app(move || {
        scroll(vstack((
            spacer().frame_height(300),
            button("tall").frame_height(500),
            spacer().frame_height(300),
        )))
        .scroll_handle(handle)
    });
    tab(&mut ui);
    ui.button("tall").expect_focused();
    let top = ui.button("tall").bounds().y0;
    assert!((0.0..=8.0).contains(&top), "top at {top}");
}

#[test]
fn an_accessibility_focus_action_reveals() {
    let mut ui = app(|| scroll(buttons("b", 20)));
    let target_node = ui.button("b 15").resolve().id;
    ui.perform_accessibility_action(ActionRequest {
        action: Action::Focus,
        target_tree: TreeId::ROOT,
        target_node,
        data: None,
    });
    ui.run_until_idle();
    expect_shown(&mut ui, "b 15");
}

#[test]
fn submitting_reveals_the_first_invalid_field() {
    let name = signal(String::new());
    let mut ui = app(move || {
        scroll(form((
            text_box(name).label("Name").required(),
            spacer().frame_height(500),
            submit_button("Send"),
        )))
    });
    // Down to the button by the wheel, then a press.
    ui.button("Send").scroll_into_view();
    ui.button("Send").click();
    ui.run_until_idle();
    let field = ui.input("Name").resolve();
    assert_eq!(Some(field.owner), ui.focused());
    assert_eq!(field.visible_bounds(), field.bounds, "the field is cut off");
}
