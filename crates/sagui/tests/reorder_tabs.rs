//! Reordering tabs by drag, by finger and by keyboard.
#![cfg(feature = "headless")]
use sagui::{
    core::accesskit::{Live, Role},
    core::touch::TouchPhase,
    headless::TestHarness,
    prelude::*,
};
use std::{cell::RefCell, rc::Rc, time::Duration};

type Moves = Rc<RefCell<Vec<Reorder<String>>>>;

struct App {
    ui: TestHarness,
    order: RwSignal<Vec<&'static str>>,
    selected: RwSignal<usize>,
    moves: Moves,
}

/// Tabs whose order the application applies, unless `refuse`.
fn app(placement: TabPlacement, refuse: bool) -> App {
    let order = signal(vec!["One", "Two", "Three", "Four"]);
    let selected = signal(0);
    let moves = Moves::default();
    let seen = moves.clone();
    let tabs = tab_control(selected, move || {
        order
            .get()
            .into_iter()
            .map(|name| {
                tab_factory_item(name, name, move |tree| {
                    label(format!("Page {name}")).build(tree)
                })
            })
            .collect::<Vec<_>>()
    })
    .placement(placement)
    .closable(true)
    .on_reorder(move |moved: Reorder<String>| {
        seen.borrow_mut().push(moved.clone());
        if !refuse {
            order.update(|o| {
                moved.apply(o, |name| name.to_string());
            });
        }
    });
    App {
        ui: TestHarness::new(tabs).with_size(600.0, 300.0),
        order,
        selected,
        moves,
    }
}

impl App {
    fn center(&mut self, name: &str) -> Point {
        self.ui.by_role(Role::Tab).name(name).center()
    }
    /// Whether a screen reader was told something that starts like this.
    fn said(&mut self, start: &str) -> bool {
        let tree = self.ui.accessibility_tree();
        tree.nodes.iter().any(|(_, node)| {
            node.live() == Some(Live::Polite) && node.label().is_some_and(|l| l.starts_with(start))
        })
    }
    /// A point of the header just past its middle, or just before it.
    fn side(&mut self, name: &str, after: bool) -> Point {
        let center = self.center(name);
        center + (if after { 6.0 } else { -6.0 }, 0.0)
    }
}

fn moved(moved: &str, target: &str, edge: DropEdge) -> Reorder<String> {
    Reorder {
        moved: vec![moved.to_owned()],
        target: target.to_owned(),
        edge,
    }
}

const CTRL_SHIFT: Modifiers = Modifiers::CTRL.union(Modifiers::SHIFT);

#[test]
fn a_tab_is_dragged_to_a_new_place_and_stays_selected() {
    let mut a = app(TabPlacement::Top, false);
    let from = a.center("One");
    let to = a.side("Three", true);
    a.ui.drag(from, to);
    assert_eq!(*a.moves.borrow(), [moved("One", "Three", DropEdge::After)]);
    assert_eq!(a.order.get(), ["Two", "Three", "One", "Four"]);
    assert_eq!(a.selected.get(), 2);
    a.ui.expect_text("Page One");
    a.ui.expect_text("Moved One to position 3 of 4");
}

#[test]
fn dragging_another_tab_takes_the_selection_with_it() {
    let mut a = app(TabPlacement::Top, false);
    let from = a.center("Four");
    let to = a.side("One", false);
    a.ui.drag(from, to);
    assert_eq!(a.order.get(), ["Four", "One", "Two", "Three"]);
    assert_eq!(a.selected.get(), 0);
    a.ui.expect_text("Page Four");
}

#[test]
fn vertical_tabs_are_split_top_and_bottom() {
    let mut a = app(TabPlacement::Left, false);
    let from = a.center("One");
    let to = a.center("Two") + (0.0, 4.0);
    a.ui.drag(from, to);
    assert_eq!(a.order.get(), ["Two", "One", "Three", "Four"]);
}

#[test]
fn a_click_and_a_drop_in_place_move_nothing() {
    let mut a = app(TabPlacement::Top, false);
    let two = a.center("Two");
    a.ui.click_at(two);
    assert_eq!(a.selected.get(), 1);
    let to = a.side("One", true);
    a.ui.drag(two, to);
    assert!(a.moves.borrow().is_empty());
    // The page is not a place for a tab.
    a.ui.drag(two, Point::new(300.0, 200.0));
    assert!(a.moves.borrow().is_empty());
}

#[test]
fn the_keyboard_moves_the_selected_tab() {
    let mut a = app(TabPlacement::Top, false);
    let two = a.center("Two");
    a.ui.click_at(two);
    a.ui.press_key(Key::PageDown, CTRL_SHIFT);
    assert_eq!(a.order.get(), ["One", "Three", "Two", "Four"]);
    assert_eq!(a.selected.get(), 2);
    a.ui.expect_text("Moved Two to position 3 of 4");
    a.ui.press_key(Key::PageUp, CTRL_SHIFT);
    a.ui.press_key(Key::PageUp, CTRL_SHIFT);
    a.ui.press_key(Key::PageUp, CTRL_SHIFT);
    assert_eq!(a.order.get(), ["Two", "One", "Three", "Four"]);
    assert_eq!(a.selected.get(), 0);
    assert_eq!(a.moves.borrow().len(), 3, "nothing to report at the end");
    // Without both keys it is not a move.
    a.ui.press_key(Key::PageDown, Modifiers::CTRL);
    assert_eq!(a.moves.borrow().len(), 3);
}

#[test]
fn an_application_that_ignores_the_move_keeps_its_order() {
    let mut a = app(TabPlacement::Top, true);
    let from = a.center("One");
    let to = a.side("Three", true);
    a.ui.drag(from, to);
    assert_eq!(a.moves.borrow().len(), 1);
    assert_eq!(a.order.get(), ["One", "Two", "Three", "Four"]);
    assert_eq!(a.selected.get(), 0);
    assert!(!a.said("Moved"));
    // Nor later, when something else makes the strip look again.
    let two = a.center("Two");
    a.ui.click_at(two);
    assert!(!a.said("Moved"));
}

#[test]
fn a_finger_moves_a_tab_after_a_long_press() {
    let mut a = app(TabPlacement::Top, false);
    let from = a.center("One");
    let to = a.side("Two", true);
    a.ui.touch(TouchPhase::Started, 0, from);
    a.ui.advance_time(Duration::from_millis(600));
    a.ui.touch(TouchPhase::Moved, 0, to);
    a.ui.touch(TouchPhase::Ended, 0, to);
    assert_eq!(a.order.get(), ["Two", "One", "Three", "Four"]);
}

#[test]
fn tabs_do_not_take_each_others_headers() {
    let moves = Moves::default();
    let strip = |names: [&'static str; 2], seen: Moves| {
        tab_control(
            signal(0),
            names
                .map(|n| tab_item(n, label(n)))
                .into_iter()
                .collect::<Vec<_>>(),
        )
        .on_reorder(move |m| seen.borrow_mut().push(m))
        .height(100.0)
    };
    let view = col![
        strip(["A", "B"], moves.clone()),
        strip(["C", "D"], moves.clone())
    ];
    let mut ui = TestHarness::new(view).with_size(400.0, 300.0);
    let from = ui.by_role(Role::Tab).name("A").center();
    let to = ui.by_role(Role::Tab).name("D").center();
    ui.drag(from, to);
    assert!(moves.borrow().is_empty());
}

#[test]
fn keyed_tabs_report_the_applications_keys() {
    let rows = signal(vec![(7u32, "Seven"), (8, "Eight"), (9, "Nine")]);
    let selected = signal(Some(7u32));
    let tabs = keyed_tabs(
        rows,
        selected,
        |r| r.0,
        |r| r.1.to_owned(),
        |id| label(format!("Page {id}")),
    )
    .on_reorder(move |m: Reorder<u32>| {
        rows.update(|rows| {
            m.apply(rows, |r| r.0);
        })
    });
    let mut ui = TestHarness::new(tabs).with_size(400.0, 200.0);
    let from = ui.by_role(Role::Tab).name("Seven").center();
    let to = ui.by_role(Role::Tab).name("Nine").center() + (6.0, 0.0);
    ui.drag(from, to);
    assert_eq!(
        rows.get().iter().map(|r| r.0).collect::<Vec<_>>(),
        [8, 9, 7]
    );
    assert_eq!(selected.get(), Some(7));
    ui.expect_text("Page 7");
}

#[test]
fn an_overflowing_strip_scrolls_while_a_tab_is_held_near_its_end() {
    for placement in [TabPlacement::Top, TabPlacement::Left] {
        let order = signal((0..12).map(|i| format!("Tab {i}")).collect::<Vec<_>>());
        let selected = signal(0);
        let tabs = tab_control(selected, move || {
            order
                .get()
                .into_iter()
                .map(|name| {
                    let page = name.clone();
                    tab_factory_item(name.clone(), name, move |tree| {
                        label(page.clone()).build(tree)
                    })
                })
                .collect::<Vec<_>>()
        })
        .placement(placement)
        .on_reorder(move |m: Reorder<String>| {
            order.update(|o| {
                m.apply(o, |s| s.clone());
            })
        });
        let mut ui = TestHarness::new(tabs).with_size(300.0, 200.0);
        let horizontal = placement == TabPlacement::Top;
        let from = ui.by_role(Role::Tab).name("Tab 0").center();
        // Just before the button that lists what does not fit.
        let end = if horizontal {
            Point::new(255.0, from.y)
        } else {
            Point::new(from.x, 160.0)
        };
        ui.press_at(from);
        ui.move_to(end);
        for _ in 0..200 {
            ui.advance_time(Duration::from_millis(16));
        }
        ui.release_at(end);
        let at = order.get().iter().position(|t| t == "Tab 0").unwrap();
        assert_eq!(at, 11, "{placement:?}: {:?}", order.get());
        assert_eq!(selected.get(), 11);
    }
}
