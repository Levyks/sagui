//! Reordering table rows by drag, by finger and by keyboard.
#![cfg(feature = "headless")]
use sagui::{
    core::accesskit::{Live, Role},
    core::touch::TouchPhase,
    headless::TestHarness,
    prelude::*,
};
use std::{cell::RefCell, collections::HashSet, rc::Rc, time::Duration};

#[derive(Clone)]
struct Task {
    id: u32,
    name: String,
}

type Moves = Rc<RefCell<Vec<Reorder<u32>>>>;

struct App {
    ui: TestHarness,
    rows: RwSignal<Vec<Task>>,
    chosen: RwSignal<HashSet<u32>>,
    moves: Moves,
}

fn tasks(count: u32) -> RwSignal<Vec<Task>> {
    let names = ["Ada", "Bob", "Cyd", "Dee", "Eve", "Fay"];
    signal(
        (0..count)
            .map(|id| Task {
                id,
                name: names
                    .get(id as usize)
                    .map_or_else(|| format!("Task {id}"), |n| (*n).to_owned()),
            })
            .collect(),
    )
}

fn name_column() -> Column<Task> {
    Column::text("Name", |t: &Task| &t.name).sort_key(|t: &Task| t.name.clone())
}

/// A table whose order the application applies, unless `refuse`.
fn app_with(
    count: u32,
    refuse: bool,
    set: impl FnOnce(Table<Task, u32>) -> Table<Task, u32>,
) -> App {
    let rows = tasks(count);
    let chosen = signal(HashSet::new());
    let moves = Moves::default();
    let seen = moves.clone();
    let view = table(rows, |t: &Task| t.id)
        .columns([Column::check(), name_column()])
        .selected_many(chosen)
        .on_reorder(move |moved: Reorder<u32>| {
            seen.borrow_mut().push(moved.clone());
            if !refuse {
                rows.update(|r| {
                    moved.apply(r, |t| t.id);
                });
            }
        });
    App {
        ui: TestHarness::new(set(view)).with_size(400.0, 300.0),
        rows,
        chosen,
        moves,
    }
}

fn app() -> App {
    app_with(5, false, |t| t)
}

impl App {
    fn ids(&self) -> Vec<u32> {
        self.rows.get().iter().map(|t| t.id).collect()
    }
    /// The middle of the cell with this text.
    fn cell(&mut self, text: &str) -> Point {
        self.ui.by_role(Role::GridCell).name(text).center()
    }
    fn below(&mut self, text: &str) -> Point {
        self.cell(text) + (0.0, 6.0)
    }
    fn said(&mut self, start: &str) -> bool {
        let tree = self.ui.accessibility_tree();
        tree.nodes.iter().any(|(_, node)| {
            node.live() == Some(Live::Polite) && node.label().is_some_and(|l| l.starts_with(start))
        })
    }
}

fn moved(moved: &[u32], target: u32, edge: DropEdge) -> Reorder<u32> {
    Reorder::new(moved.to_vec(), target, edge)
}

#[test]
fn a_row_is_dragged_to_a_new_place() {
    let mut a = app();
    let from = a.cell("Ada");
    let to = a.below("Cyd");
    a.ui.drag(from, to);
    assert_eq!(*a.moves.borrow(), [moved(&[0], 2, DropEdge::After)]);
    assert_eq!(a.ids(), [1, 2, 0, 3, 4]);
    // The check column's ticks are the selection, which a drag does not change.
    assert_eq!(a.chosen.get(), HashSet::new());
    assert!(a.said("Moved Ada to position 3 of 5"));
}

#[test]
fn dragging_a_selected_row_takes_the_whole_selection() {
    let mut a = app();
    let ada = a.cell("Ada");
    a.ui.click_at(ada);
    let cyd = a.cell("Cyd");
    a.ui.click_at_with_modifiers(cyd, Modifiers::CTRL);
    let to = a.below("Eve");
    a.ui.drag(cyd, to);
    assert_eq!(*a.moves.borrow(), [moved(&[0, 2], 4, DropEdge::After)]);
    assert_eq!(a.ids(), [1, 3, 4, 0, 2]);
    assert_eq!(a.chosen.get(), HashSet::from([0, 2]));
    assert!(a.said("Moved 2 items to position 4 of 5"));
}

#[test]
fn a_click_on_one_of_a_selection_still_selects_only_it() {
    let mut a = app();
    let ada = a.cell("Ada");
    a.ui.click_at(ada);
    let cyd = a.cell("Cyd");
    a.ui.click_at_with_modifiers(cyd, Modifiers::CTRL);
    a.ui.advance_time(Duration::from_secs(1));
    a.ui.click_at(cyd);
    assert_eq!(a.chosen.get(), HashSet::from([2]));
    assert!(a.moves.borrow().is_empty());
}

#[test]
fn a_check_box_and_a_drop_in_place_move_nothing() {
    let mut a = app();
    let from = a.ui.by_role(Role::CheckBox).name("Ada").center();
    let to = a.below("Cyd");
    a.ui.drag(from, to);
    let bob = a.cell("Bob");
    let near = a.below("Ada");
    a.ui.drag(bob, near);
    assert!(a.moves.borrow().is_empty());
}

#[test]
fn alt_and_an_arrow_move_the_row_under_the_cursor() {
    let mut a = app();
    let bob = a.cell("Bob");
    a.ui.click_at(bob);
    a.ui.press_key(Key::Down, Modifiers::ALT);
    assert_eq!(a.ids(), [0, 2, 1, 3, 4]);
    assert!(a.said("Moved Bob to position 3 of 5"));
    // The cursor is still on it.
    a.ui.press_key(Key::Down, Modifiers::ALT);
    assert_eq!(a.ids(), [0, 2, 3, 1, 4]);
    a.ui.press_key(Key::Up, Modifiers::ALT);
    a.ui.press_key(Key::Up, Modifiers::ALT);
    a.ui.press_key(Key::Up, Modifiers::ALT);
    a.ui.press_key(Key::Up, Modifiers::ALT);
    assert_eq!(a.ids(), [1, 0, 2, 3, 4]);
    assert_eq!(a.moves.borrow().len(), 5);
    assert_eq!(a.chosen.get(), HashSet::from([1]));
}

#[test]
fn a_move_the_application_ignores_is_not_announced() {
    let mut a = app_with(5, true, |t| t);
    let from = a.cell("Ada");
    let to = a.below("Cyd");
    a.ui.drag(from, to);
    assert_eq!(a.moves.borrow().len(), 1);
    assert!(!a.said("Moved"));
    a.rows.update(|r| r[4].name = "Zed".into());
    a.cell("Zed");
    assert!(!a.said("Moved"));
}

#[test]
fn a_sorted_table_does_not_reorder_unless_asked() {
    let sort = |a: &mut App| {
        a.ui.by_role(Role::ColumnHeader).name("Name").click();
    };
    let mut a = app();
    sort(&mut a);
    let from = a.cell("Ada");
    let to = a.below("Cyd");
    a.ui.drag(from, to);
    a.ui.click_at(from);
    a.ui.press_key(Key::Down, Modifiers::ALT);
    assert!(a.moves.borrow().is_empty());

    let mut a = app_with(5, false, |t| t.reorder_in_any_view(true));
    sort(&mut a);
    let from = a.cell("Ada");
    let to = a.below("Cyd");
    a.ui.drag(from, to);
    assert_eq!(*a.moves.borrow(), [moved(&[0], 2, DropEdge::After)]);
}

#[test]
fn a_filtered_table_does_not_reorder_until_every_row_shows_again() {
    let hide = signal(true);
    let mut a = app_with(5, false, |t| {
        t.filter(move |t: &Task| !hide.get() || t.id != 1)
    });
    let from = a.cell("Ada");
    let to = a.below("Cyd");
    a.ui.drag(from, to);
    assert!(a.moves.borrow().is_empty());
    hide.set(false);
    let from = a.cell("Ada");
    let to = a.below("Cyd");
    a.ui.advance_time(Duration::from_secs(1));
    a.ui.drag(from, to);
    assert_eq!(a.moves.borrow().len(), 1);
}

#[test]
fn a_finger_moves_a_row_after_a_long_press() {
    let mut a = app();
    let from = a.cell("Ada");
    let to = a.below("Bob");
    a.ui.touch(TouchPhase::Started, 0, from);
    a.ui.advance_time(Duration::from_millis(600));
    a.ui.touch(TouchPhase::Moved, 0, to);
    a.ui.touch(TouchPhase::Ended, 0, to);
    assert_eq!(a.ids(), [1, 0, 2, 3, 4]);
}

#[test]
fn a_long_table_scrolls_while_a_row_is_held_near_its_end() {
    let mut a = app_with(60, false, |t| t);
    let from = a.cell("Ada");
    let end = Point::new(from.x, 294.0);
    a.ui.press_at(from);
    a.ui.move_to(end);
    for _ in 0..600 {
        a.ui.advance_time(Duration::from_millis(16));
    }
    a.ui.release_at(end);
    assert_eq!(a.ids().iter().position(|&id| id == 0), Some(59));
    assert!(a.said("Moved Ada to position 60 of 60"));
}

#[test]
fn dragging_a_column_header_moves_no_row() {
    let mut a = app();
    let header = a.ui.by_role(Role::ColumnHeader).name("Name").center();
    let to = a.below("Cyd");
    a.ui.drag(header, to);
    assert!(a.moves.borrow().is_empty());
}

#[test]
fn the_scroll_thumb_scrolls_and_drags_nothing() {
    let ends = Rc::new(RefCell::new(0));
    let seen = ends.clone();
    let mut a = app_with(60, false, |t| {
        t.draggable(|| 1u32)
            .on_drag_end(move |_| *seen.borrow_mut() += 1)
    });
    let top = a.cell("Ada").y;
    // The thumb starts at the top of the bar, over the first rows.
    a.ui.drag(Point::new(391.0, top), Point::new(391.0, top + 100.0));
    a.ui.by_role(Role::GridCell).name("Ada").expect_count(0);
    assert_eq!(*ends.borrow(), 0, "the table itself is not dragged");
    assert!(a.moves.borrow().is_empty(), "nor a row");
}
