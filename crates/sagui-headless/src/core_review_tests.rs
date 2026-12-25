//! How the pieces of the tree work together: update order, popups, focus,
//! gestures and what views that come and go leave behind.

use super::*;
use sagui_core::geometry::Point;
use sagui_core::reactive::{Effect, memo, signal};
use sagui_core::tree::PopupOptions;
use sagui_widgets::{button, dialog, dyn_view, for_each, label, vstack};
use std::cell::RefCell;
use std::rc::Rc;

fn quiet(ui: &mut TestHarness) -> bool {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ui.pump_frame())).is_ok()
}

#[test]
fn a_child_is_not_asked_before_the_parent_that_removes_it() {
    // The number of views before decides the ids, and so the order of the map.
    for before in 0..40usize {
        let user = signal(Some(String::from("ana")));
        let mut ui = TestHarness::new(vstack((
            for_each(move || (0..before).collect::<Vec<_>>(), |_, _| label("x")),
            dyn_view(
                move || user.get().is_some(),
                move |some| some.then(|| label(move || user.get().unwrap())),
            ),
        )));
        user.set(None);
        assert!(quiet(&mut ui), "{before} views before");
    }
}

#[test]
fn a_popup_goes_with_its_opener_before_what_is_in_it_is_asked() {
    for before in 0..40usize {
        let user = signal(Some(String::from("ana")));
        let mut ui = TestHarness::new(vstack((
            for_each(move || (0..before).collect::<Vec<_>>(), |_, _| label("x")),
            dyn_view(
                move || user.get().is_some(),
                move |some| {
                    some.then(|| {
                        button("open").on_click_with(move |cx| {
                            cx.popup(label(move || user.get().unwrap())).open();
                        })
                    })
                },
            ),
        )));
        let open = ui.tree.semantics();
        let open = open.iter().find(|n| n.name() == "open").unwrap().bounds;
        ui.click_at(open.center());
        assert!(ui.tree.has_open_popups());
        user.set(None);
        assert!(quiet(&mut ui), "{before} views before");
        assert!(!ui.tree.has_open_popups());
    }
}

/// What the reactivity guide says to do in a row.
#[test]
fn a_memo_and_an_effect_of_a_row_that_read_with_get_outlive_it_quietly() {
    let items = signal(vec![1, 2, 3]);
    let mut ui = TestHarness::new(vstack((dyn_view(
        move || items.with(Vec::len),
        move |&len| {
            let i = len - 1;
            let name = memo(move || items.with(|v| v.get(i).copied()));
            Effect::new(move || {
                items.with(|v| v.get(i).copied());
            });
            label(move || format!("{:?}", name.get()))
        },
    ),)));
    items.update(|v| {
        v.pop();
    });
    assert!(quiet(&mut ui));
    assert!(ui.drawn_texts().contains(&"Some(2)"));
}

/// A popup and a dialog that open in the middle of a drag, from a timer or from
/// the target under it, leave the preview where it is and on top.
#[test]
fn what_opens_during_a_drag_leaves_the_preview() {
    for from_target in [false, true] {
        let ask = signal(false);
        let ends = Rc::new(RefCell::new(Vec::new()));
        let e = ends.clone();
        let mut ui = TestHarness::new(vstack((
            button("source")
                .draggable(|| 7u32)
                .drag_preview(|| label("ghost"))
                .on_drag_end(move |effect| e.borrow_mut().push(effect)),
            button("over").on_click_with(|cx| {
                cx.popup(label("menu")).open();
            }),
            label("target")
                .height(200.0)
                .on_drop(|_: u32, _| {})
                .on_drag_over(move |over| {
                    if over && from_target {
                        ask.set(true);
                    }
                }),
            dialog(ask, || label("question")),
        )));
        let from = ui.button("source").center();
        let opener = ui.button("over").resolve().owner;
        ui.press_at(from);
        let over = ui.by_text("target").center();
        ui.move_to(Point::new(from.x + 20.0, from.y));
        ui.move_to(over);
        ui.pump_frame();
        let anchor = Point::new(5.0, 250.0);
        ui.tree
            .show_popup(Some(opener), anchor, PopupOptions::new(), label("menu"));
        ask.set(true);
        ui.pump_frame();
        ui.move_to(Point::new(over.x + 1.0, over.y));
        ui.pump_frame();

        assert!(ui.tree.is_dragging());
        let texts = ui.drawn_texts();
        let at = |name: &str| texts.iter().position(|t| *t == name);
        let ghost = at("ghost").unwrap_or_else(|| panic!("no preview in {texts:?}"));
        assert!(at("menu") < Some(ghost) && at("question") < Some(ghost));
        ui.release_at(over);
        assert_eq!(ends.borrow().len(), 1);
    }
}
