//! Where the focus goes when what had it is removed or covered, and what the
//! keyboard and assistive technology can reach: popups, tooltips, busy areas,
//! scrolling, and the custom actions that stand in for drags and key chords.
#![cfg(all(feature = "headless", feature = "a11y"))]

use sagui::core::accesskit::{
    Action, ActionData, ActionRequest, Node, NodeId as A11yId, Role, TreeId,
};
use sagui::headless::TestApp;
use sagui::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

fn mount<V: View + 'static>(view: impl FnOnce() -> V) -> TestApp {
    TestApp::builder()
        .size(700, 700)
        .mount(move || vstack((button("Before"), view(), button("After"))))
}

fn key(ui: &mut TestApp, key: Key) {
    ui.press_key(key, Modifiers::empty());
}

fn back(ui: &mut TestApp) {
    ui.press_key(Key::Tab, Modifiers::SHIFT);
}

fn find(ui: &TestApp, role: Role, name: &str) -> (A11yId, Node) {
    let all = ui.accessibility_tree().nodes;
    all.iter()
        .find(|(_, n)| n.role() == role && n.label().unwrap_or("") == name)
        .cloned()
        .unwrap_or_else(|| {
            let seen: Vec<_> = all.iter().map(|(_, n)| (n.role(), n.label())).collect();
            panic!("no {role:?} named {name:?} in {seen:?}")
        })
}

/// The name of what has the focus, empty for nothing.
fn at(ui: &TestApp) -> String {
    let update = ui.accessibility_tree();
    update
        .nodes
        .iter()
        .find(|(id, n)| *id == update.focus && n.role() != Role::Window)
        .and_then(|(_, n)| n.label())
        .unwrap_or("")
        .to_owned()
}

#[track_caller]
fn tab_to(ui: &mut TestApp, name: &str) {
    for _ in 0..20 {
        key(ui, Key::Tab);
        if at(ui) == name {
            return;
        }
    }
    panic!("Tab never reaches {name:?}");
}

fn send(ui: &mut TestApp, target_node: A11yId, action: Action, data: Option<ActionData>) {
    ui.perform_accessibility_action(ActionRequest {
        action,
        target_tree: TreeId::ROOT,
        target_node,
        data,
    });
}

#[track_caller]
fn act(ui: &mut TestApp, role: Role, name: &str, action: Action) {
    let (id, node) = find(ui, role, name);
    assert!(
        node.supports_action(action),
        "{name:?} does not offer {action:?}"
    );
    send(ui, id, action, None);
}

/// Picks the custom action of this name on a node.
#[track_caller]
fn custom(ui: &mut TestApp, role: Role, name: &str, what: &str) {
    let (id, node) = find(ui, role, name);
    assert!(node.supports_action(Action::CustomAction), "{name:?}");
    let offered: Vec<_> = node
        .custom_actions()
        .iter()
        .map(|a| (a.id, a.description.to_string()))
        .collect();
    let (chosen, _) = offered
        .iter()
        .find(|(_, d)| d == what)
        .unwrap_or_else(|| panic!("{name:?} offers {offered:?}, not {what:?}"));
    let data = ActionData::CustomAction(*chosen);
    send(ui, id, Action::CustomAction, Some(data));
}

#[derive(Clone, Default)]
struct Log(Rc<RefCell<Vec<String>>>);

impl Log {
    fn say(&self, what: impl Into<String>) {
        self.0.borrow_mut().push(what.into());
    }

    fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.0.borrow_mut())
    }
}

fn names() -> Vec<String> {
    vec!["One".into(), "Two".into(), "Three".into()]
}

// ----- what was focused is gone ----------------------------------------------

/// Three "Delete" buttons; each takes its own row away.
fn deletable(rows: RwSignal<Vec<u32>>, log: &Log) -> TestApp {
    let log = log.clone();
    mount(move || {
        for_each_keyed(
            move || rows.get(),
            |n| *n,
            move |_, item| {
                let n = item.get();
                let log = log.clone();
                button(format!("Delete {n}")).on_click(move || {
                    log.say(n.to_string());
                    rows.update(|all| all.retain(|x| *x != n));
                })
            },
        )
    })
}

#[test]
fn a_removed_button_leaves_the_focus_empty_and_its_place_kept() {
    let (rows, log) = (signal(vec![1, 2, 3]), Log::default());
    let mut ui = deletable(rows, &log);
    tab_to(&mut ui, "Delete 2");
    key(&mut ui, Key::Enter);
    assert_eq!(at(&ui), "");
    // Enter again does nothing: no neighbour has taken the focus.
    key(&mut ui, Key::Enter);
    assert_eq!(log.take(), ["2"]);
    key(&mut ui, Key::Tab);
    assert_eq!(at(&ui), "Delete 3");
}

#[test]
fn shift_tab_after_a_removal_goes_to_what_was_before() {
    let (rows, log) = (signal(vec![1, 2, 3]), Log::default());
    let mut ui = deletable(rows, &log);
    tab_to(&mut ui, "Delete 2");
    key(&mut ui, Key::Enter);
    back(&mut ui);
    assert_eq!(at(&ui), "Delete 1");
}

#[test]
fn removing_the_last_goes_on_to_what_follows_the_list() {
    let (rows, log) = (signal(vec![1]), Log::default());
    let mut ui = deletable(rows, &log);
    tab_to(&mut ui, "Delete 1");
    key(&mut ui, Key::Enter);
    key(&mut ui, Key::Tab);
    assert_eq!(at(&ui), "After");
}

#[test]
fn inside_a_modal_the_place_is_kept_inside() {
    let rows = signal(vec![1, 2]);
    let mut ui = mount(move || {
        dialog(signal(true), move || {
            vstack((
                button("First"),
                for_each_keyed(
                    move || rows.get(),
                    |n| *n,
                    move |_, item| {
                        let n = item.get();
                        button(format!("Delete {n}"))
                            .on_click(move || rows.update(|all| all.retain(|x| *x != n)))
                    },
                ),
            ))
        })
    });
    tab_to(&mut ui, "Delete 2");
    key(&mut ui, Key::Enter);
    assert_eq!(at(&ui), "");
    key(&mut ui, Key::Tab);
    assert!(
        !["", "Before", "After", "Delete 2"].contains(&at(&ui).as_str()),
        "left the dialog: {:?}",
        at(&ui)
    );
}

// ----- popup() ----------------------------------------------------------------

fn popped(open: RwSignal<bool>) -> TestApp {
    mount(move || {
        popup(
            open,
            button("Anchor").on_click(move || open.set(true)),
            || vstack((button("First"), button("Second"))),
        )
    })
}

#[test]
fn tab_enters_an_open_popup_and_goes_on_after_its_anchor() {
    let open = signal(false);
    let mut ui = popped(open);
    tab_to(&mut ui, "Anchor");
    key(&mut ui, Key::Enter);
    assert_eq!(at(&ui), "Anchor", "opening does not move the focus");
    key(&mut ui, Key::Tab);
    assert_eq!(at(&ui), "First");
    back(&mut ui);
    assert_eq!(at(&ui), "Anchor");
    assert!(open.get(), "going back does not close it");
    key(&mut ui, Key::Tab);
    key(&mut ui, Key::Tab);
    assert_eq!(at(&ui), "Second");
    key(&mut ui, Key::Tab);
    assert_eq!(at(&ui), "After");
    assert!(!open.get());
}

#[test]
fn a_popup_with_nothing_to_focus_is_passed_by() {
    let open = signal(false);
    let mut ui = mount(move || {
        popup(
            open,
            button("Anchor").on_click(move || open.set(true)),
            || label("Only words"),
        )
    });
    tab_to(&mut ui, "Anchor");
    key(&mut ui, Key::Enter);
    key(&mut ui, Key::Tab);
    assert_eq!(at(&ui), "After");
    assert!(!open.get());
}

// ----- tooltips ---------------------------------------------------------------

#[test]
fn a_tooltip_shows_on_keyboard_focus_and_goes_on_escape_or_blur() {
    let mut ui = mount(|| tooltip(button("Hint"), "What it does"));
    let shown = |ui: &TestApp| ui.drawn_texts().contains(&"What it does");
    tab_to(&mut ui, "Hint");
    assert!(!shown(&ui), "only after the delay");
    ui.advance_time(Duration::from_millis(600));
    assert!(shown(&ui));
    key(&mut ui, Key::Escape);
    assert!(!shown(&ui));
    assert_eq!(at(&ui), "Hint");
    key(&mut ui, Key::Tab);
    back(&mut ui);
    ui.advance_time(Duration::from_millis(600));
    assert!(shown(&ui), "again on coming back");
    key(&mut ui, Key::Tab);
    ui.advance_time(Duration::from_millis(600));
    assert!(!shown(&ui));
}

// ----- busy -------------------------------------------------------------------

#[test]
fn what_a_busy_scrim_covers_is_out_of_reach_and_gets_the_focus_back() {
    let (busy, log) = (signal(false), Log::default());
    let inner = log.clone();
    let mut ui = mount(move || {
        let log = inner.clone();
        busy_indicator(busy, button("Save").on_click(move || log.say("save")))
    });
    tab_to(&mut ui, "Save");
    let (save, _) = find(&ui, Role::Button, "Save");
    busy.set(true);
    ui.pump_frame();
    assert_eq!(at(&ui), "");
    key(&mut ui, Key::Enter);
    assert!(find(&ui, Role::Button, "Save").1.is_disabled());
    send(&mut ui, save, Action::Click, None);
    send(&mut ui, save, Action::Focus, None);
    assert_eq!(at(&ui), "");
    assert!(log.take().is_empty(), "reached through the scrim");
    busy.set(false);
    ui.pump_frame();
    assert_eq!(at(&ui), "Save");
    // Moving away while covered is not undone.
    busy.set(true);
    ui.pump_frame();
    key(&mut ui, Key::Tab);
    assert_eq!(at(&ui), "After");
    busy.set(false);
    ui.pump_frame();
    assert_eq!(at(&ui), "After");
}

// ----- scrolling --------------------------------------------------------------

fn lines(focusable: bool) -> TestApp {
    mount(move || {
        let rows = vstack(
            (0..30)
                .map(|n| label(format!("Line {n}")))
                .collect::<Vec<_>>(),
        );
        let extra = focusable.then(|| button("Inside"));
        scroll_viewer(vstack((extra, rows))).height(120.0)
    })
}

fn scrolled(ui: &TestApp) -> f64 {
    let all = ui.accessibility_tree().nodes;
    let view = all.iter().find(|(_, n)| n.role() == Role::ScrollView);
    view.and_then(|(_, n)| n.scroll_y()).unwrap()
}

#[test]
fn a_scroll_viewer_with_nothing_to_focus_takes_the_keys_itself() {
    let mut ui = lines(false);
    tab_to(&mut ui, "Before");
    key(&mut ui, Key::Tab);
    assert_ne!(at(&ui), "After", "not a tab stop");
    key(&mut ui, Key::Down);
    let one = scrolled(&ui);
    assert!(one > 0.0);
    key(&mut ui, Key::PageDown);
    assert!(scrolled(&ui) > one);
    key(&mut ui, Key::End);
    let end = scrolled(&ui);
    assert!(end > 300.0);
    key(&mut ui, Key::PageUp);
    assert!(scrolled(&ui) < end);
    key(&mut ui, Key::Home);
    assert_eq!(scrolled(&ui), 0.0);
    key(&mut ui, Key::Tab);
    assert_eq!(at(&ui), "After");
}

#[test]
fn keys_that_nothing_inside_used_scroll_and_it_is_no_extra_tab_stop() {
    let mut ui = lines(true);
    tab_to(&mut ui, "Before");
    key(&mut ui, Key::Tab);
    assert_eq!(at(&ui), "Inside");
    key(&mut ui, Key::Down);
    assert!(scrolled(&ui) > 0.0);
}

#[test]
fn a_scroll_viewer_with_everything_in_view_is_passed_by() {
    let mut ui = mount(|| scroll_viewer(label("Short")).height(120.0));
    tab_to(&mut ui, "Before");
    key(&mut ui, Key::Tab);
    assert_eq!(at(&ui), "After");
}

#[test]
fn a_scroll_viewer_scrolls_by_accessibility() {
    let mut ui = lines(false);
    let view = |ui: &TestApp| find(ui, Role::ScrollView, "");
    let (id, node) = view(&ui);
    assert!(node.supports_action(Action::ScrollDown));
    assert!(!node.supports_action(Action::ScrollUp));
    send(&mut ui, id, Action::ScrollDown, None);
    assert!(scrolled(&ui) > 0.0);
    assert!(view(&ui).1.supports_action(Action::ScrollUp));
    send(&mut ui, id, Action::ScrollUp, None);
    assert_eq!(scrolled(&ui), 0.0);
}

// ----- names, fields and menus ------------------------------------------------

#[test]
fn a_splitter_is_named_by_the_locale_or_by_its_label() {
    let ui = mount(|| hsplitter(signal(0.5), label("a"), label("b")).frame_height(60.0));
    find(&ui, Role::Splitter, "Resize");
    let ui = mount(|| {
        hsplitter(signal(0.5), label("a"), label("b"))
            .label("Sidebar width")
            .frame_height(60.0)
    });
    find(&ui, Role::Splitter, "Sidebar width");
}

#[test]
fn a_custom_field_tells_its_control_not_a_wrapper() {
    let value = signal(0);
    let mut ui = mount(move || {
        form((
            form_field(value, checkbox("", signal(false)))
                .label("Stars")
                .required_when(|n| *n == 0),
            submit_button("Send"),
        ))
    });
    let check = find(&ui, Role::CheckBox, "Stars").1;
    assert!(check.is_required());
    assert!(check.invalid().is_none());
    act(&mut ui, Role::Button, "Send", Action::Click);
    let check = find(&ui, Role::CheckBox, "Stars").1;
    assert!(check.invalid().is_some() && check.description().is_some());
    let all = ui.accessibility_tree().nodes;
    assert!(
        !all.iter()
            .any(|(_, n)| n.role() == Role::Group && n.is_required())
    );
}

#[test]
fn assistive_technology_can_ask_for_a_context_menu() {
    let log = Log::default();
    let inner = log.clone();
    let mut ui = mount(move || {
        let log = inner.clone();
        let items = vec![MenuItem::action("Open", move |_| log.say("open"))];
        context_menu(button("Area"), items)
    });
    act(&mut ui, Role::Button, "Area", Action::ShowContextMenu);
    act(&mut ui, Role::MenuItem, "Open", Action::Click);
    assert_eq!(log.take(), ["open"]);
}

#[test]
fn the_navigation_fold_button_takes_the_focus() {
    let mut ui = mount(|| {
        navigation_view(signal(0), vec![nav_item("Home", label("home"))]).frame_height(200.0)
    });
    act(&mut ui, Role::Button, "Toggle navigation", Action::Focus);
    assert_eq!(at(&ui), "Toggle navigation");
    key(&mut ui, Key::Enter);
    let node = find(&ui, Role::Button, "Toggle navigation").1;
    assert_eq!(node.is_expanded(), Some(false));
}

// ----- custom actions ---------------------------------------------------------

fn moves(log: &Log) -> impl Fn(Reorder<String>) + 'static {
    let log = log.clone();
    move |m: Reorder<String>| log.say(format!("{} {:?} {}", m.moved[0], m.edge, m.target))
}

#[test]
fn list_table_and_tree_rows_move_by_custom_actions() {
    let log = Log::default();
    let report = moves(&log);
    let mut ui = mount(move || {
        list(signal(names()), |s| s.clone())
            .format_label(String::clone)
            .on_reorder(report)
            .frame_height(150.0)
    });
    custom(&mut ui, Role::ListBoxOption, "Two", "Move up");
    custom(&mut ui, Role::ListBoxOption, "Two", "Move down");
    assert_eq!(log.take(), ["Two Before One", "Two After Three"]);

    let report = moves(&log);
    let mut ui = mount(move || {
        table(signal(names()), |s| s.clone())
            .columns([Column::text("Name", |s: &String| s)])
            .on_reorder(report)
            .frame_height(200.0)
    });
    custom(&mut ui, Role::Row, "Two", "Move up");
    assert_eq!(log.take(), ["Two Before One"]);

    let report = moves(&log);
    let mut ui = mount(move || {
        tree(signal(names()), |s| s.clone())
            .format_label(String::clone)
            .on_reorder(report)
            .frame_height(150.0)
    });
    custom(&mut ui, Role::TreeItem, "Two", "Move down");
    assert_eq!(log.take(), ["Two After Three"]);
}

#[test]
fn a_list_that_cannot_reorder_offers_no_moves() {
    let ui = mount(|| {
        list(signal(names()), |s| s.clone())
            .format_label(String::clone)
            .frame_height(150.0)
    });
    let row = find(&ui, Role::ListBoxOption, "Two").1;
    assert!(row.custom_actions().is_empty());
}

#[test]
fn columns_move_and_resize_by_custom_actions() {
    let mut ui = mount(|| {
        table(signal(names()), |s| s.clone())
            .columns([
                Column::text("Name", |s: &String| s),
                Column::text("Again", |s: &String| s),
            ])
            .configurable_columns()
            .frame_height(200.0)
    });
    let place = |ui: &TestApp| {
        let node = find(ui, Role::ColumnHeader, "Name").1;
        let b = node.bounds().unwrap();
        (b.x0, b.x1 - b.x0)
    };
    let before = place(&ui);
    custom(&mut ui, Role::ColumnHeader, "Name", "Wider");
    assert!(place(&ui).1 > before.1);
    custom(&mut ui, Role::ColumnHeader, "Name", "Narrower");
    assert_eq!(place(&ui).1, before.1);
    custom(&mut ui, Role::ColumnHeader, "Name", "Move right");
    assert!(place(&ui).0 > before.0);
    custom(&mut ui, Role::ColumnHeader, "Name", "Move left");
    assert_eq!(place(&ui).0, before.0);
}

fn tabbed(log: &Log) -> TestApp {
    let (closed, report) = (log.clone(), moves(log));
    mount(move || {
        let items = signal(names());
        keyed_tabs(
            items,
            signal(Some("One".to_owned())),
            |s| s.clone(),
            |s| s.clone(),
            |s| label(s.clone()),
        )
        .on_reorder(report)
        .on_close(move |i| {
            closed.say(format!("close {i}"));
            items.update(|all| {
                all.remove(i);
            });
        })
        .frame_height(120.0)
    })
}

#[test]
fn a_tab_closes_with_delete() {
    let log = Log::default();
    let mut ui = tabbed(&log);
    tab_to(&mut ui, "One");
    key(&mut ui, Key::Right);
    key(&mut ui, Key::Delete);
    assert_eq!(log.take(), ["close 1"]);
}

#[test]
fn tabs_move_and_close_by_custom_actions() {
    let log = Log::default();
    let mut ui = tabbed(&log);
    custom(&mut ui, Role::Tab, "Two", "Move left");
    custom(&mut ui, Role::Tab, "Two", "Move right");
    assert_eq!(log.take(), ["Two Before One", "Two After Three"]);
    custom(&mut ui, Role::Tab, "Three", "Close");
    assert_eq!(log.take(), ["close 2"]);
}

#[derive(Clone, PartialEq)]
struct Folder(String, Vec<Folder>);

#[test]
fn tree_rows_go_into_and_out_of_a_branch_by_custom_actions() {
    let log = Log::default();
    let report = moves(&log);
    let mut ui = mount(move || {
        let leaf = |name: &str| Folder(name.into(), vec![]);
        let all = vec![
            leaf("One"),
            Folder("Two".into(), vec![leaf("Child")]),
            leaf("Three"),
        ];
        tree(signal(all), |f| f.0.clone())
            .children(|f| &f.1)
            .format_label(|f| f.0.clone())
            .expanded(signal(["Two".to_owned()].into()))
            .on_reorder(report)
            .frame_height(150.0)
    });
    custom(&mut ui, Role::TreeItem, "Three", "Move into the item above");
    custom(&mut ui, Role::TreeItem, "Child", "Move out a level");
    assert_eq!(log.take(), ["Three Into Two", "Child After Two"]);
}
