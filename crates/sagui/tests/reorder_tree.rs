//! Reordering tree nodes by drag, by finger and by keyboard.
#![cfg(feature = "headless")]
use sagui::{
    core::accesskit::{Live, Role},
    core::touch::TouchPhase,
    headless::TestHarness,
    prelude::*,
};
use std::{cell::RefCell, collections::HashSet, rc::Rc, time::Duration};

#[derive(Clone)]
struct Node {
    name: &'static str,
    children: Vec<Node>,
}

fn node(name: &'static str, children: Vec<Node>) -> Node {
    Node { name, children }
}

fn take(nodes: &mut Vec<Node>, names: &[&str], out: &mut Vec<Node>) {
    for n in nodes.iter_mut() {
        take(&mut n.children, names, out);
    }
    let mut i = 0;
    while i < nodes.len() {
        if names.contains(&nodes[i].name) {
            out.push(nodes.remove(i));
        } else {
            i += 1;
        }
    }
}

fn put(nodes: &mut Vec<Node>, moved: &Reorder<&'static str>, taken: &mut Vec<Node>) {
    if let Some(at) = nodes.iter().position(|n| n.name == moved.target) {
        if moved.edge == DropEdge::Into {
            nodes[at].children.append(taken);
        } else {
            let at = at + usize::from(moved.edge == DropEdge::After);
            nodes.splice(at..at, taken.drain(..));
        }
        return;
    }
    for n in nodes {
        put(&mut n.children, moved, taken);
    }
}

fn outline(nodes: &[Node]) -> String {
    nodes
        .iter()
        .map(|n| match n.children.len() {
            0 => n.name.to_owned(),
            _ => format!("{}[{}]", n.name, outline(&n.children)),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

type Moves = Rc<RefCell<Vec<Reorder<&'static str>>>>;

struct App {
    ui: TestHarness,
    nodes: RwSignal<Vec<Node>>,
    chosen: RwSignal<HashSet<&'static str>>,
    open: RwSignal<HashSet<&'static str>>,
    moves: Moves,
}

fn sample() -> Vec<Node> {
    vec![
        node("Docs", vec![node("Cv", vec![]), node("Tax", vec![])]),
        node("Music", vec![node("Jazz", vec![])]),
        node("Notes", vec![]),
        node("Todo", vec![]),
    ]
}

/// A tree whose nodes the application moves, unless `refuse`.
fn app_with(
    open: &[&'static str],
    refuse: bool,
    set: impl FnOnce(Tree<Node, &'static str>) -> Tree<Node, &'static str>,
) -> App {
    let nodes = signal(sample());
    let chosen = signal(HashSet::new());
    let open = signal(open.iter().copied().collect::<HashSet<_>>());
    let moves = Moves::default();
    let seen = moves.clone();
    let view = tree(nodes, |n: &Node| n.name)
        .children(|n| &n.children)
        .label(|n| n.name)
        .selected_many(chosen)
        .expanded(open)
        .on_reorder(move |moved: Reorder<&'static str>| {
            seen.borrow_mut().push(moved.clone());
            if !refuse {
                nodes.update(|nodes| {
                    let mut taken = Vec::new();
                    take(nodes, &moved.moved, &mut taken);
                    put(nodes, &moved, &mut taken);
                });
            }
        });
    App {
        ui: TestHarness::new(set(view)).with_size(300.0, 400.0),
        nodes,
        chosen,
        open,
        moves,
    }
}

fn app() -> App {
    app_with(&["Docs"], false, |t| t)
}

impl App {
    fn outline(&self) -> String {
        outline(&self.nodes.get())
    }
    fn row(&mut self, name: &str) -> Point {
        self.ui.by_role(Role::TreeItem).name(name).center()
    }
    /// Near the top, the middle or the bottom of a row.
    fn at(&mut self, name: &str, dy: f64) -> Point {
        self.row(name) + (0.0, dy)
    }
    fn drag(&mut self, from: &str, to: &str, dy: f64) {
        self.ui.advance_time(Duration::from_secs(1));
        let from = self.row(from);
        let to = self.at(to, dy);
        self.ui.drag(from, to);
    }
    fn click(&mut self, name: &str) {
        self.ui.advance_time(Duration::from_secs(1));
        let at = self.row(name);
        self.ui.click_at(at);
    }
    fn alt(&mut self, key: Key) {
        self.ui.press_key(key, Modifiers::ALT);
    }
    fn said(&mut self, start: &str) -> bool {
        let tree = self.ui.accessibility_tree();
        tree.nodes.iter().any(|(_, node)| {
            node.live() == Some(Live::Polite) && node.label().is_some_and(|l| l.starts_with(start))
        })
    }
}

const BELOW: f64 = 11.0;
const ABOVE: f64 = -11.0;

fn moved(moved: &[&'static str], target: &'static str, edge: DropEdge) -> Reorder<&'static str> {
    Reorder {
        moved: moved.to_vec(),
        target,
        edge,
    }
}

#[test]
fn a_node_is_dragged_between_and_into_others() {
    let mut a = app();
    a.drag("Todo", "Notes", ABOVE);
    assert_eq!(a.outline(), "Docs[Cv Tax] Music[Jazz] Todo Notes");
    assert!(a.said("Moved Todo to position 3 of 4"));
    a.drag("Notes", "Music", 0.0);
    assert_eq!(
        *a.moves.borrow().last().unwrap(),
        moved(&["Notes"], "Music", DropEdge::Into)
    );
    assert_eq!(a.outline(), "Docs[Cv Tax] Music[Jazz Notes] Todo");
    // The closed folder opens to show what arrived.
    assert!(a.said("Moved Notes into Music"));
    assert!(a.open.get().contains("Music"));
    a.row("Notes");
}

#[test]
fn just_below_an_open_folder_is_its_first_place() {
    let mut a = app();
    a.drag("Todo", "Docs", BELOW);
    assert_eq!(
        a.moves.borrow()[0],
        moved(&["Todo"], "Cv", DropEdge::Before)
    );
    assert!(a.said("Moved Todo to position 1 of 3"));
}

#[test]
fn a_node_never_goes_into_itself() {
    let mut a = app();
    a.drag("Docs", "Cv", ABOVE);
    a.drag("Docs", "Tax", BELOW);
    a.drag("Docs", "Docs", 0.0);
    // Already there.
    a.drag("Cv", "Tax", ABOVE);
    assert!(a.moves.borrow().is_empty());
}

#[test]
fn a_leaf_takes_nothing_unless_the_application_says_which_do() {
    let mut a = app();
    a.drag("Todo", "Notes", 2.0);
    assert!(a.moves.borrow().iter().all(|m| m.edge != DropEdge::Into));

    let mut a = app_with(&["Docs"], false, |t| {
        t.can_drop(|m: &Reorder<&'static str>| m.edge != DropEdge::Into || m.target == "Notes")
    });
    a.drag("Todo", "Music", 0.0);
    assert!(a.moves.borrow().is_empty());
    a.drag("Todo", "Notes", 0.0);
    assert_eq!(a.outline(), "Docs[Cv Tax] Music[Jazz] Notes[Todo]");
}

#[test]
fn a_selection_moves_together_and_takes_what_is_under_it() {
    let mut a = app();
    a.click("Docs");
    for name in ["Cv", "Notes"] {
        a.ui.advance_time(Duration::from_secs(1));
        let at = a.row(name);
        a.ui.click_at_with_modifiers(at, Modifiers::CTRL);
    }
    a.drag("Notes", "Todo", BELOW);
    assert_eq!(
        *a.moves.borrow(),
        [moved(&["Docs", "Notes"], "Todo", DropEdge::After)]
    );
    assert_eq!(a.outline(), "Music[Jazz] Todo Docs[Cv Tax] Notes");
    assert!(a.said("Moved 2 items to position 3 of 4"));
    assert_eq!(a.chosen.get().len(), 3);
}

#[test]
fn alt_and_the_arrows_move_among_siblings_and_levels() {
    let mut a = app();
    a.click("Notes");
    a.alt(Key::Up);
    assert_eq!(a.outline(), "Docs[Cv Tax] Notes Music[Jazz] Todo");
    a.alt(Key::Down);
    a.alt(Key::Right);
    assert_eq!(a.outline(), "Docs[Cv Tax] Music[Jazz Notes] Todo");
    assert!(a.said("Moved Notes into Music"));
    a.alt(Key::Left);
    assert_eq!(a.outline(), "Docs[Cv Tax] Music[Jazz] Notes Todo");
    assert!(a.said("Moved Notes to position 3 of 4"));
    // The cursor stayed on it: the top level has nowhere further out.
    a.alt(Key::Left);
    assert_eq!(a.moves.borrow().len(), 4);
}

#[test]
fn a_move_the_application_ignores_is_not_announced() {
    let mut a = app_with(&["Docs"], true, |t| t);
    a.drag("Todo", "Music", 0.0);
    assert_eq!(a.moves.borrow().len(), 1);
    assert!(!a.said("Moved"));
    assert!(!a.open.get().contains("Music"));
}

#[test]
fn a_filtered_tree_does_not_reorder_unless_asked() {
    for any in [false, true] {
        let mut a = app_with(&[], false, |t| t.filter_text("o").reorder_in_any_view(any));
        a.drag("Todo", "Notes", ABOVE);
        assert_eq!(a.moves.borrow().len(), usize::from(any), "{any}");
    }
}

#[test]
fn a_finger_moves_a_node_after_a_long_press() {
    let mut a = app();
    let from = a.row("Todo");
    let to = a.at("Notes", ABOVE);
    a.ui.touch(TouchPhase::Started, 0, from);
    a.ui.advance_time(Duration::from_millis(600));
    a.ui.touch(TouchPhase::Moved, 0, to);
    a.ui.touch(TouchPhase::Ended, 0, to);
    assert_eq!(a.outline(), "Docs[Cv Tax] Music[Jazz] Todo Notes");
}

#[test]
fn a_long_tree_scrolls_while_a_node_is_held_near_its_end() {
    let names: Vec<&'static str> = (0..60)
        .map(|i| &*Box::leak(format!("Item {i}").into_boxed_str()))
        .collect();
    let mut a = app_with(&[], false, |t| t);
    a.nodes.set(names.iter().map(|n| node(n, vec![])).collect());
    let from = a.row("Item 0");
    let end = Point::new(from.x, 395.0);
    a.ui.press_at(from);
    a.ui.move_to(end);
    for _ in 0..600 {
        a.ui.advance_time(Duration::from_millis(16));
    }
    a.ui.release_at(end);
    assert_eq!(a.nodes.get().last().unwrap().name, "Item 0");
    assert!(a.said("Moved Item 0 to position 60 of 60"));
}
