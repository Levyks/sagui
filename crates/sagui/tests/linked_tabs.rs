//! Moving tabs from one strip to another, by pointer, finger, keyboard and
//! accessibility actions.
#![cfg(feature = "headless")]
use sagui::{
    core::accesskit::{Action, ActionData, ActionRequest, Live, Role, TreeId},
    core::reactive::current_epoch,
    core::render::RenderCommand,
    core::touch::TouchPhase,
    headless::TestHarness,
    prelude::*,
};
use std::{cell::RefCell, rc::Rc, time::Duration};

/// The accent, which the drop mark is drawn with.
const ACCENT: Color = Color::rgb(2, 3, 251);

type Moves = Rc<RefCell<Vec<TabMove<String, u32>>>>;
type Group = (u32, RwSignal<Vec<String>>, RwSignal<usize>);

struct App {
    ui: TestHarness,
    groups: Vec<Group>,
    moves: Moves,
    reorders: Rc<RefCell<usize>>,
}

#[derive(Clone, Copy, Default)]
struct Setup {
    /// The application ignores what it is told.
    refuse: bool,
    /// No `on_reorder`.
    fixed: bool,
}

fn group(id: u32, names: &[&str]) -> Group {
    let names = names.iter().map(|n| n.to_string()).collect();
    (id, signal(names), signal(0))
}

fn strip(
    group: Group,
    link: &TabLink<String, u32>,
    setup: Setup,
    reorders: Rc<RefCell<usize>>,
) -> sagui::widgets::TabControl {
    let (id, names, selected) = group;
    let tabs = tab_control(selected, move || {
        names
            .get()
            .into_iter()
            .map(|name| {
                let page = name.clone();
                tab_factory_item(name.clone(), name, move |tree| {
                    label(format!("Page {page}")).build(tree)
                })
            })
            .collect::<Vec<_>>()
    })
    .closable(true)
    .linked(link, id);
    if setup.fixed {
        return tabs;
    }
    tabs.on_reorder(move |moved: Reorder<String>| {
        *reorders.borrow_mut() += 1;
        names.update(|names| {
            moved.apply(names, |n| n.clone());
        });
    })
}

fn link_to(groups: &[Group], moves: Moves, refuse: bool) -> TabLink<String, u32> {
    let groups = groups.to_vec();
    tab_link(move |m: TabMove<String, u32>| {
        moves.borrow_mut().push(m.clone());
        if refuse {
            return;
        }
        let of = |id| groups.iter().find(|g| g.0 == id).unwrap().1;
        let (from, to) = (of(m.from), of(m.to));
        let mut left = from.get();
        let mut right = to.get();
        if let Some(item) = m.take_from(&mut left, |n| n.clone())
            && m.insert_into(&mut right, item, |n| n.clone()).is_none()
        {
            from.set(left);
            to.set(right);
        }
    })
}

/// Two strips side by side, 300 wide each.
fn two(left: &[&str], right: &[&str], setup: Setup) -> App {
    let groups = vec![group(10, left), group(20, right)];
    let moves = Moves::default();
    let reorders = Rc::new(RefCell::new(0));
    let link = link_to(&groups, moves.clone(), setup.refuse);
    let view = row![
        strip(groups[0], &link, setup, reorders.clone()).width(300.0),
        strip(groups[1], &link, setup, reorders.clone()).width(300.0),
    ];
    let ui = TestHarness::new(view)
        .with_size(600.0, 300.0)
        .bind_theme(Theme::indigo().configure(|t| t.colors.accent = ACCENT));
    App {
        ui,
        groups,
        moves,
        reorders,
    }
}

fn standard() -> App {
    two(
        &["One", "Two", "Three"],
        &["Four", "Five"],
        Setup::default(),
    )
}

impl App {
    fn center(&mut self, name: &str) -> Point {
        self.ui.by_role(Role::Tab).name(name).center()
    }
    fn names(&self, strip: usize) -> Vec<String> {
        self.groups[strip].1.get()
    }
    fn chosen(&self, strip: usize) -> String {
        self.names(strip)[self.groups[strip].2.get()].clone()
    }
    fn said(&mut self, start: &str) -> bool {
        let tree = self.ui.accessibility_tree();
        tree.nodes.iter().any(|(_, node)| {
            node.live() == Some(Live::Polite) && node.label().is_some_and(|l| l.starts_with(start))
        })
    }
    /// The role and value of what has the focus: a strip is named by its tab.
    fn focus(&mut self) -> Option<String> {
        let tree = self.ui.accessibility_tree();
        let node = tree.nodes.iter().find(|(id, _)| *id == tree.focus);
        node.and_then(|(_, n)| n.label().or(n.value()).map(str::to_owned))
    }
    fn marks(&self) -> usize {
        self.ui
            .commands()
            .iter()
            .filter(|c| match c {
                RenderCommand::FillRect { rect, brush, .. } => {
                    let c = brush.primary_color();
                    (c.r, c.g, c.b) == (ACCENT.r, ACCENT.g, ACCENT.b)
                        && rect.height() > rect.width()
                }
                _ => false,
            })
            .count()
    }
}

fn list(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| n.to_string()).collect()
}

fn went(key: &str, from: u32, to: u32, at: Option<(&str, DropEdge)>) -> TabMove<String, u32> {
    TabMove {
        key: key.into(),
        from,
        to,
        at: at.map(|(k, e)| (k.into(), e)),
    }
}

#[test]
fn a_tab_is_dragged_to_the_other_strip_and_back() {
    let mut a = standard();
    let from = a.center("Two");
    let to = a.center("Four") + (-6.0, 0.0);
    a.ui.press_at(from);
    a.ui.move_to(to);
    assert_eq!(a.marks(), 1, "one insertion mark while held");
    a.ui.release_at(to);
    assert_eq!(a.marks(), 0);
    assert_eq!(
        *a.moves.borrow(),
        [went("Two", 10, 20, Some(("Four", DropEdge::Before)))]
    );
    assert_eq!(a.names(0), list(&["One", "Three"]));
    assert_eq!(a.names(1), list(&["Two", "Four", "Five"]));
    assert_eq!(a.chosen(1), "Two");
    // The tab that took its place.
    assert_eq!(a.chosen(0), "Three");
    a.ui.expect_text("Page Two");
    a.ui.expect_text("Page Three");
    assert!(a.said("Moved Two to position 1 of 3"));
    assert_eq!(a.focus().as_deref(), Some("Two"));

    let from = a.center("Five");
    let to = a.center("Three") + (6.0, 0.0);
    a.ui.drag(from, to);
    assert_eq!(a.names(0), list(&["One", "Three", "Five"]));
    assert_eq!(a.names(1), list(&["Two", "Four"]));
    assert_eq!(a.chosen(0), "Five");
    assert_eq!(a.moves.borrow().len(), 2);
    assert_eq!(*a.reorders.borrow(), 0);
}

#[test]
fn past_the_last_header_is_the_end() {
    let mut a = standard();
    let from = a.center("One");
    let y = a.center("Five").y;
    a.ui.drag(from, Point::new(590.0, y));
    assert_eq!(
        *a.moves.borrow(),
        [went("One", 10, 20, Some(("Five", DropEdge::After)))]
    );
    assert_eq!(a.names(1), list(&["Four", "Five", "One"]));
}

#[test]
fn an_empty_strip_takes_a_tab_and_the_last_tab_can_leave() {
    let mut a = two(&["One"], &[], Setup::default());
    let from = a.center("One");
    let to = Point::new(450.0, from.y);
    a.ui.press_at(from);
    a.ui.move_to(to);
    assert_eq!(a.marks(), 1);
    a.ui.release_at(to);
    assert_eq!(*a.moves.borrow(), [went("One", 10, 20, None)]);
    assert_eq!(a.names(1), list(&["One"]));
    assert!(a.names(0).is_empty());
    a.ui.expect_text("Page One");
    assert_eq!(a.marks(), 0);
    // And back again, into the one that is empty now.
    let from = a.center("One");
    let to = Point::new(150.0, from.y);
    a.ui.drag(from, to);
    assert_eq!(a.names(0), list(&["One"]));
}

#[test]
fn moving_writes_each_selection_once() {
    let mut a = standard();
    let from = a.center("Two");
    a.ui.click_at(from);
    let to = a.center("Five") + (6.0, 0.0);
    a.ui.press_at(from);
    a.ui.move_to(to);
    let before = current_epoch();
    a.ui.release_at(to);
    a.ui.pump_frame();
    // Two lists, the target's selection and the signal that has the target read its
    // tabs once more before taking focus. In the source the neighbour is where the
    // moved tab was, so there is nothing to write.
    assert_eq!(current_epoch() - before, 4);
}

#[test]
fn within_a_strip_it_is_an_ordinary_reorder() {
    let mut a = standard();
    let from = a.center("One");
    let to = a.center("Three") + (6.0, 0.0);
    a.ui.drag(from, to);
    assert_eq!(a.names(0), list(&["Two", "Three", "One"]));
    assert_eq!(*a.reorders.borrow(), 1);
    assert!(a.moves.borrow().is_empty());
}

#[test]
fn without_on_reorder_a_drop_in_its_own_strip_does_nothing() {
    let setup = Setup {
        fixed: true,
        ..Setup::default()
    };
    let mut a = two(&["One", "Two"], &["Three"], setup);
    let from = a.center("One");
    let to = a.center("Two") + (6.0, 0.0);
    a.ui.press_at(from);
    a.ui.move_to(to);
    assert_eq!(a.marks(), 0);
    a.ui.release_at(to);
    assert_eq!(a.names(0), list(&["One", "Two"]));
    assert!(a.moves.borrow().is_empty());
    let to = a.center("Three") + (6.0, 0.0);
    let from = a.center("One");
    a.ui.drag(from, to);
    assert_eq!(a.names(1), list(&["Three", "One"]));
}

#[test]
fn an_ignored_move_leaves_focus_and_selections_alone() {
    let setup = Setup {
        refuse: true,
        ..Setup::default()
    };
    let mut a = two(&["One", "Two"], &["Three", "Four"], setup);
    let from = a.center("Two");
    a.ui.click_at(from);
    let to = a.center("Four") + (6.0, 0.0);
    a.ui.drag(from, to);
    assert_eq!(a.moves.borrow().len(), 1);
    assert_eq!(
        (a.chosen(0).as_str(), a.chosen(1).as_str()),
        ("Two", "Three")
    );
    assert_eq!(a.focus().as_deref(), Some("Two"));
    assert!(!a.said("Moved"));
    // Nor when the other strip changes for another reason later.
    let three = a.center("Three");
    a.ui.click_at(three);
    a.groups[1].1.update(|n| n.push("Two".into()));
    a.ui.pump_frame();
    assert_eq!(a.chosen(1), "Three");
}

#[test]
fn a_key_the_target_already_has_is_reported_and_nothing_more() {
    let mut a = two(&["One", "Two"], &["Two", "Four"], Setup::default());
    // "Two" of the left strip onto the right one, which has a "Two".
    let from = a.ui.accessibility_tree();
    let from = from
        .nodes
        .iter()
        .filter_map(|(_, n)| (n.label() == Some("Two")).then(|| n.bounds()).flatten())
        .map(|b| Point::new((b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0))
        .find(|p| p.x < 300.0)
        .unwrap();
    let to = a.center("Four") + (6.0, 0.0);
    a.ui.drag(from, to);
    assert_eq!(a.moves.borrow().len(), 1);
    assert_eq!(a.names(0), list(&["One", "Two"]));
    assert_eq!(a.names(1), list(&["Two", "Four"]));
}

#[test]
fn a_finger_moves_a_tab_after_a_long_press() {
    let mut a = standard();
    let from = a.center("One");
    let to = a.center("Five") + (6.0, 0.0);
    a.ui.touch(TouchPhase::Started, 0, from);
    a.ui.advance_time(Duration::from_millis(600));
    a.ui.touch(TouchPhase::Moved, 0, to);
    a.ui.touch(TouchPhase::Ended, 0, to);
    assert_eq!(a.names(1), list(&["Four", "Five", "One"]));
}

#[test]
fn escape_cancels() {
    let mut a = standard();
    let from = a.center("One");
    let to = a.center("Four");
    a.ui.press_at(from);
    a.ui.move_to(to);
    a.ui.press_key(Key::Escape, Modifiers::empty());
    assert_eq!(a.marks(), 0);
    a.ui.release_at(to);
    assert!(a.moves.borrow().is_empty());
}

#[test]
fn a_tab_removed_while_dragged_moves_nothing() {
    let mut a = standard();
    let from = a.center("Two");
    let to = a.center("Four");
    a.ui.press_at(from);
    a.ui.move_to(to);
    a.groups[0].1.update(|n| n.retain(|n| n != "Two"));
    a.ui.pump_frame();
    a.ui.move_to(to + (1.0, 0.0));
    a.ui.release_at(to);
    assert!(a.moves.borrow().is_empty());
}

#[test]
fn a_strip_removed_while_dragging_moves_nothing() {
    let groups = [group(10, &["One", "Two"]), group(20, &["Three"])];
    let moves = Moves::default();
    let link = link_to(&groups, moves.clone(), false);
    let shown = signal(true);
    let (left, right) = (groups[0], groups[1]);
    let view = dyn_view(
        move || shown.get(),
        move |&both| {
            let reorders = Rc::new(RefCell::new(0));
            let keep = strip(right, &link, Setup::default(), reorders.clone()).width(300.0);
            if both {
                let gone = strip(left, &link, Setup::default(), reorders).width(300.0);
                row![keep, gone].boxed()
            } else {
                row![keep].boxed()
            }
        },
    );
    let mut ui = TestHarness::new(view).with_size(600.0, 300.0);
    let from = ui.by_role(Role::Tab).name("One").center();
    let to = ui.by_role(Role::Tab).name("Three").center();
    ui.press_at(from);
    ui.move_to(to);
    shown.set(false);
    ui.pump_frame();
    let to = ui.by_role(Role::Tab).name("Three").center();
    ui.move_to(to);
    ui.release_at(to);
    assert!(moves.borrow().is_empty());
}

#[test]
fn strips_that_are_not_connected_do_not_take_each_other() {
    let moves = Moves::default();
    let first = vec![group(1, &["A", "B"])];
    let second = vec![group(2, &["C"])];
    let one = link_to(&first, moves.clone(), false);
    let other = link_to(&second, moves.clone(), false);
    let reorders = Rc::new(RefCell::new(0));
    let plain = tab_control(signal(0), vec![tab_item("D", label("d"))])
        .on_reorder(|_| panic!("not its own"));
    let view = row![
        strip(first[0], &one, Setup::default(), reorders.clone()).width(200.0),
        strip(second[0], &other, Setup::default(), reorders.clone()).width(200.0),
        plain.width(200.0),
    ];
    let mut ui = TestHarness::new(view).with_size(600.0, 300.0);
    let from = ui.by_role(Role::Tab).name("A").center();
    for target in ["C", "D"] {
        let to = ui.by_role(Role::Tab).name(target).center();
        ui.drag(from, to);
    }
    let d = ui.by_role(Role::Tab).name("D").center();
    ui.drag(d, from);
    assert!(moves.borrow().is_empty());
}

const CTRL_ALT: Modifiers = Modifiers::CTRL.union(Modifiers::ALT);

#[test]
fn the_keyboard_moves_the_selected_tab_and_focus_follows() {
    let mut a = standard();
    let one = a.center("One");
    a.ui.click_at(one);
    a.ui.press_key(Key::PageUp, CTRL_ALT);
    assert!(a.moves.borrow().is_empty(), "no strip before the first");
    a.ui.press_key(Key::PageDown, CTRL_ALT);
    assert_eq!(
        *a.moves.borrow(),
        [went("One", 10, 20, Some(("Five", DropEdge::After)))]
    );
    assert_eq!(a.chosen(1), "One");
    assert_eq!(a.focus().as_deref(), Some("One"));
    assert!(a.said("Moved One to position 3 of 3"));
    a.ui.press_key(Key::PageDown, CTRL_ALT);
    assert_eq!(a.moves.borrow().len(), 1, "no strip after the last");
    // Focus is there: the next key acts on that strip.
    a.ui.press_key(Key::PageUp, Modifiers::META.union(Modifiers::ALT));
    assert_eq!(a.names(0), list(&["Two", "Three", "One"]));
    assert_eq!(a.chosen(0), "One");
}

/// Strips are built in one order and shown in another.
fn three(hidden: RwSignal<bool>) -> (TestHarness, Vec<Group>, Moves) {
    let groups = vec![group(1, &["A", "a"]), group(2, &["B"]), group(3, &["C"])];
    let moves = Moves::default();
    let link = link_to(&groups, moves.clone(), false);
    let reorders = Rc::new(RefCell::new(0));
    let make = |g| strip(g, &link, Setup::default(), reorders.clone()).width(200.0);
    let (last, first, middle) = (make(groups[2]), make(groups[0]), make(groups[1]));
    let view = dock![
        last.dock_right(),
        first.dock_left(),
        middle.visible(move || !hidden.get()),
    ];
    let ui = TestHarness::new(view).with_size(600.0, 300.0);
    (ui, groups, moves)
}

#[test]
fn next_is_in_reading_order_and_passes_over_the_hidden() {
    for hidden in [false, true] {
        let (mut ui, groups, moves) = three(signal(hidden));
        let a = ui.by_role(Role::Tab).name("A").center();
        ui.click_at(a);
        ui.press_key(Key::PageDown, CTRL_ALT);
        let next = if hidden { 3 } else { 2 };
        assert_eq!(moves.borrow()[0].to, next, "hidden {hidden}");
        assert_eq!(groups[next as usize - 1].1.get().last().unwrap(), "A");
    }
}

fn actions(ui: &TestHarness, tab: &str) -> Vec<String> {
    let tree = ui.accessibility_tree();
    let (_, node) = tree
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::Tab && n.label() == Some(tab))
        .unwrap();
    node.custom_actions()
        .iter()
        .map(|a| a.description.to_string())
        .collect()
}

fn perform(ui: &mut TestHarness, tab: &str, action: &str) {
    let tree = ui.accessibility_tree();
    let (id, node) = tree
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::Tab && n.label() == Some(tab))
        .unwrap();
    let chosen = node
        .custom_actions()
        .iter()
        .find(|a| &*a.description == action)
        .unwrap();
    ui.perform_accessibility_action(ActionRequest {
        action: Action::CustomAction,
        target_tree: TreeId::ROOT,
        target_node: *id,
        data: Some(ActionData::CustomAction(chosen.id)),
    });
}

#[test]
fn accessibility_actions_move_a_tab_and_are_offered_only_where_they_go_somewhere() {
    let mut a = standard();
    let next = "Move to the next tab group";
    let previous = "Move to the previous tab group";
    assert!(actions(&a.ui, "Two").contains(&next.to_owned()));
    assert!(!actions(&a.ui, "Two").contains(&previous.to_owned()));
    assert!(actions(&a.ui, "Four").contains(&previous.to_owned()));
    assert!(!actions(&a.ui, "Four").contains(&next.to_owned()));
    perform(&mut a.ui, "Two", next);
    assert_eq!(a.names(1), list(&["Four", "Five", "Two"]));
    assert_eq!(a.chosen(1), "Two");
    assert_eq!(a.focus().as_deref(), Some("Two"));

    let alone = vec![group(1, &["Solo"])];
    let link = link_to(&alone, Moves::default(), false);
    let ui = TestHarness::new(strip(alone[0], &link, Setup::default(), Default::default()))
        .with_size(300.0, 200.0);
    let offered = actions(&ui, "Solo");
    assert!(!offered.contains(&next.to_owned()) && !offered.contains(&previous.to_owned()));
}

#[test]
fn strips_that_are_built_again_still_take_focus_and_selection() {
    let groups = [group(10, &["One", "Two"]), group(20, &["Three"])];
    let version = signal(0);
    let (left, right) = (groups[0], groups[1]);
    // The application builds both strips again with every move.
    let link = tab_link(move |m: TabMove<String, u32>| {
        let mut lists = vec![left.1.get(), right.1.get()];
        let mut at = m.clone();
        (at.from, at.to) = (0, 1);
        assert_eq!((m.from, m.to), (10, 20));
        let item = at.take_from(&mut lists[0], |n| n.clone()).unwrap();
        assert!(at.insert_into(&mut lists[1], item, |n| n.clone()).is_none());
        right.1.set(lists.pop().unwrap());
        left.1.set(lists.pop().unwrap());
        version.update(|v| *v += 1);
    });
    let view = dyn_view(
        move || version.get(),
        move |_| {
            let reorders = Rc::new(RefCell::new(0));
            row![
                strip(left, &link, Setup::default(), reorders.clone()).width(300.0),
                strip(right, &link, Setup::default(), reorders).width(300.0),
            ]
        },
    );
    let mut ui = TestHarness::new(view).with_size(600.0, 300.0);
    let one = ui.by_role(Role::Tab).name("One").center();
    ui.click_at(one);
    ui.press_key(Key::PageDown, CTRL_ALT);
    ui.pump_frame();
    ui.pump_frame();
    assert_eq!(right.2.get(), 1);
    let tree = ui.accessibility_tree();
    let focused = tree.nodes.iter().find(|(id, _)| *id == tree.focus);
    assert_eq!(focused.and_then(|(_, n)| n.label()), Some("One"));
}

#[test]
fn an_empty_side_strip_keeps_a_row_to_drop_on() {
    let groups = [group(10, &["One", "Two"]), group(20, &[])];
    let moves = Moves::default();
    let link = link_to(&groups, moves.clone(), false);
    let reorders = Rc::new(RefCell::new(0));
    let make = |g| {
        strip(g, &link, Setup::default(), reorders.clone())
            .placement(TabPlacement::Left)
            .width(300.0)
    };
    let view = row![make(groups[0]), make(groups[1])];
    let mut ui = TestHarness::new(view).with_size(600.0, 300.0);
    let from = ui.by_role(Role::Tab).name("One").center();
    ui.drag(from, Point::new(350.0, from.y));
    assert_eq!(*moves.borrow(), [went("One", 10, 20, None)]);
}

/// A group splits when a tab is dropped on the right edge of a page.
#[test]
fn a_drop_on_a_page_reaches_the_applications_target() {
    let taken: Rc<RefCell<Vec<(String, u32)>>> = Default::default();
    let link: TabLink<String, u32> = tab_link(|_| panic!("not dropped on a strip"));
    let make = |id: u32, name: &'static str| {
        let taken = taken.clone();
        tab_control(
            signal(0),
            vec![tab_factory_item(name, name, move |tree| {
                let taken = taken.clone();
                label(format!("Page {name}"))
                    .on_drop(move |tab: TabDrag<String, u32>, _| {
                        taken.borrow_mut().push((tab.key, tab.from));
                    })
                    .size(280.0, 150.0)
                    .build(tree)
            })],
        )
        .linked(&link, id)
        .width(300.0)
    };
    let view = row![make(1, "A"), make(2, "B")];
    let mut ui = TestHarness::new(view).with_size(600.0, 300.0);
    let from = ui.by_role(Role::Tab).name("A").center();
    // Its own page, then the other one.
    for x in [150.0, 450.0] {
        ui.drag(from, Point::new(x, 100.0));
    }
    assert_eq!(*taken.borrow(), [("A".to_owned(), 1), ("A".to_owned(), 1)]);
}

#[test]
fn an_overflowing_target_scrolls_under_the_held_tab() {
    let left = ["Solo"];
    let right: Vec<String> = (0..12).map(|i| format!("Tab {i}")).collect();
    let right: Vec<&str> = right.iter().map(String::as_str).collect();
    let mut a = two(&left, &right, Setup::default());
    let from = a.center("Solo");
    // Just before the button that lists what does not fit.
    let end = Point::new(555.0, from.y);
    a.ui.press_at(from);
    a.ui.move_to(end);
    for _ in 0..300 {
        a.ui.advance_time(Duration::from_millis(16));
    }
    a.ui.release_at(end);
    assert_eq!(a.names(1).last().unwrap(), "Solo", "{:?}", a.names(1));
}
