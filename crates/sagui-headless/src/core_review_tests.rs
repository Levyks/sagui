//! How the pieces of the tree work together: update order, popups, focus,
//! gestures and what views that come and go leave behind.

use super::*;
use sagui_core::reactive::signal;
use sagui_widgets::{button, dyn_view, for_each, label, vstack};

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
