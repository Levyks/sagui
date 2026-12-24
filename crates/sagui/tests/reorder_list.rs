//! Reordering list rows by drag, by finger and by keyboard.
#![cfg(feature = "headless")]
use sagui::{
    core::accesskit::{Live, Role},
    core::touch::TouchPhase,
    headless::TestHarness,
    prelude::*,
};
use std::{cell::RefCell, rc::Rc, time::Duration};

type Moves = Rc<RefCell<Vec<Reorder<&'static str>>>>;

struct App {
    ui: TestHarness,
    rows: RwSignal<Vec<&'static str>>,
    chosen: RwSignal<Vec<&'static str>>,
    moves: Moves,
}

/// A list whose order the application applies, unless `refuse`.
fn app_with(
    rows: Vec<&'static str>,
    refuse: bool,
    set: impl FnOnce(List<&'static str, &'static str>) -> List<&'static str, &'static str>,
) -> App {
    let rows = signal(rows);
    let chosen = signal(Vec::new());
    let moves = Moves::default();
    let seen = moves.clone();
    let view = list(rows, |s: &&'static str| *s)
        .label(|s: &&'static str| *s)
        .selected_many(chosen)
        .on_reorder(move |moved: Reorder<&'static str>| {
            seen.borrow_mut().push(moved.clone());
            if !refuse {
                rows.update(|r| {
                    moved.apply(r, |s| *s);
                });
            }
        });
    App {
        ui: TestHarness::new(set(view)).with_size(300.0, 300.0),
        rows,
        chosen,
        moves,
    }
}

fn app() -> App {
    app_with(vec!["Ada", "Bob", "Cyd", "Dee", "Eve"], false, |l| l)
}

impl App {
    fn row(&mut self, name: &str) -> Point {
        self.ui.by_role(Role::ListBoxOption).name(name).center()
    }
    fn below(&mut self, name: &str) -> Point {
        self.row(name) + (0.0, 6.0)
    }
    fn said(&mut self, start: &str) -> bool {
        let tree = self.ui.accessibility_tree();
        tree.nodes.iter().any(|(_, node)| {
            node.live() == Some(Live::Polite) && node.label().is_some_and(|l| l.starts_with(start))
        })
    }
}

fn moved(moved: &[&'static str], target: &'static str, edge: DropEdge) -> Reorder<&'static str> {
    Reorder {
        moved: moved.to_vec(),
        target,
        edge,
    }
}

#[test]
fn a_row_is_dragged_to_a_new_place() {
    let mut a = app();
    let from = a.row("Ada");
    let to = a.below("Cyd");
    a.ui.drag(from, to);
    assert_eq!(*a.moves.borrow(), [moved(&["Ada"], "Cyd", DropEdge::After)]);
    assert_eq!(a.rows.get(), ["Bob", "Cyd", "Ada", "Dee", "Eve"]);
    assert_eq!(a.chosen.get(), ["Ada"]);
    assert!(a.said("Moved Ada to position 3 of 5"));
}

#[test]
fn dragging_a_selected_row_takes_the_whole_selection() {
    let mut a = app();
    let ada = a.row("Ada");
    a.ui.click_at(ada);
    let cyd = a.row("Cyd");
    a.ui.click_at_with_modifiers(cyd, Modifiers::CTRL);
    a.ui.advance_time(Duration::from_secs(1));
    let to = a.below("Eve");
    a.ui.drag(cyd, to);
    assert_eq!(a.rows.get(), ["Bob", "Dee", "Eve", "Ada", "Cyd"]);
    assert_eq!(a.chosen.get().len(), 2);
    assert!(a.said("Moved 2 items to position 4 of 5"));
    // A plain click still narrows to the row.
    a.ui.advance_time(Duration::from_secs(1));
    let ada = a.row("Ada");
    a.ui.click_at(ada);
    assert_eq!(a.chosen.get(), ["Ada"]);
}

#[test]
fn alt_and_an_arrow_move_the_row_under_the_cursor() {
    let mut a = app();
    let bob = a.row("Bob");
    a.ui.click_at(bob);
    a.ui.press_key(Key::Down, Modifiers::ALT);
    a.ui.press_key(Key::Down, Modifiers::ALT);
    assert_eq!(a.rows.get(), ["Ada", "Cyd", "Dee", "Bob", "Eve"]);
    a.ui.press_key(Key::Up, Modifiers::ALT);
    assert_eq!(a.rows.get(), ["Ada", "Cyd", "Bob", "Dee", "Eve"]);
    assert_eq!(a.chosen.get(), ["Bob"]);
    assert!(a.said("Moved Bob to position 3 of 5"));
}

#[test]
fn a_move_the_application_ignores_is_not_announced() {
    let mut a = app_with(vec!["Ada", "Bob", "Cyd"], true, |l| l);
    let from = a.row("Ada");
    let to = a.below("Cyd");
    a.ui.drag(from, to);
    assert_eq!(a.moves.borrow().len(), 1);
    assert!(!a.said("Moved"));
    a.rows.update(|r| r[2] = "Zed");
    a.row("Zed");
    assert!(!a.said("Moved"));
}

#[test]
fn a_filtered_or_grouped_list_does_not_reorder_unless_asked() {
    for any in [false, true] {
        let mut a = app_with(vec!["Ada", "Bob", "Cyd", "Dee"], false, |l| {
            l.filter(|s: &&'static str| *s != "Bob")
                .reorder_in_any_view(any)
        });
        let from = a.row("Ada");
        let to = a.below("Cyd");
        a.ui.drag(from, to);
        assert_eq!(a.moves.borrow().len(), usize::from(any));
    }
    let mut a = app_with(vec!["Ada", "Bob"], false, |l| l.group_by(|_| "All"));
    let from = a.row("Ada");
    let to = a.below("Bob");
    a.ui.drag(from, to);
    assert!(a.moves.borrow().is_empty());
}

#[test]
fn a_finger_moves_a_row_after_a_long_press() {
    let mut a = app();
    let from = a.row("Ada");
    let to = a.below("Bob");
    a.ui.touch(TouchPhase::Started, 0, from);
    a.ui.advance_time(Duration::from_millis(600));
    a.ui.touch(TouchPhase::Moved, 0, to);
    a.ui.touch(TouchPhase::Ended, 0, to);
    assert_eq!(a.rows.get(), ["Bob", "Ada", "Cyd", "Dee", "Eve"]);
}

#[test]
fn a_long_list_scrolls_while_a_row_is_held_near_its_end() {
    let names: Vec<&'static str> = (0..60)
        .map(|i| &*Box::leak(format!("Item {i}").into_boxed_str()))
        .collect();
    let mut a = app_with(names, false, |l| l);
    let from = a.row("Item 0");
    let end = Point::new(from.x, 295.0);
    a.ui.press_at(from);
    a.ui.move_to(end);
    for _ in 0..600 {
        a.ui.advance_time(Duration::from_millis(16));
    }
    a.ui.release_at(end);
    assert_eq!(a.rows.get().iter().position(|&s| s == "Item 0"), Some(59));
    assert!(a.said("Moved Item 0 to position 60 of 60"));
}

#[test]
fn rows_without_a_name_are_still_announced_properly() {
    let rows = signal(vec![1u32, 2, 3]);
    let view = list(rows, |n: &u32| *n)
        .item(|row: Row<u32>| label(move || format!("n{}", row.with(|n| *n))))
        .on_reorder(move |m: Reorder<u32>| {
            rows.update(|r| {
                m.apply(r, |n| *n);
            })
        });
    let mut ui = TestHarness::new(view).with_size(300.0, 200.0);
    let from = ui.by_text("n1").center();
    let to = ui.by_text("n3").center() + (0.0, 6.0);
    ui.drag(from, to);
    assert_eq!(rows.get(), [2, 3, 1]);
    ui.expect_text("Moved the item to position 3 of 3");
}
