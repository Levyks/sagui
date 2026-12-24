//! Tree options: opening a branch from its name, and the states without rows.
#![cfg(feature = "headless")]
use sagui::core::accesskit::Role;
use sagui::{
    core::event::{Key, Modifiers},
    headless::TestApp,
    prelude::*,
};
use std::collections::HashSet;

struct Item {
    name: &'static str,
    children: Vec<Item>,
}

fn fruit() -> RwSignal<Vec<Item>> {
    signal(vec![Item {
        name: "Fruit",
        children: vec![Item {
            name: "Pear",
            children: vec![],
        }],
    }])
}

fn pear_shown(ui: &mut TestApp) -> bool {
    ui.run_until_idle();
    ui.drawn_texts().contains(&"Pear")
}

#[test]
fn a_click_on_a_branchs_name_opens_and_closes_it() {
    for filtered in [false, true] {
        let items = fruit();
        let mut ui = TestApp::builder().size(300., 300.).mount(move || {
            let tree = tree(items, |i| i.name)
                .children(|i| &i.children)
                .label(|i| i.name)
                .expand_on_click();
            if filtered {
                tree.filter(|i| i.name == "Pear")
            } else {
                tree
            }
        });
        // A filter starts with its matches shown.
        assert_eq!(pear_shown(&mut ui), filtered);
        ui.by_role(Role::TreeItem).name("Fruit").click();
        assert_eq!(pear_shown(&mut ui), !filtered);
        ui.advance_time(std::time::Duration::from_secs(1));
        ui.by_role(Role::TreeItem).name("Fruit").click();
        assert_eq!(pear_shown(&mut ui), filtered);
        // Enter does what a click does.
        ui.press_key(Key::Enter, Modifiers::empty());
        assert_eq!(pear_shown(&mut ui), !filtered);
    }
}

#[test]
fn a_double_click_on_a_branchs_name_toggles_it_once() {
    let items = fruit();
    let mut ui = TestApp::builder().size(300., 300.).mount(move || {
        tree(items, |i| i.name)
            .children(|i| &i.children)
            .label(|i| i.name)
            .expand_on_click()
    });
    ui.by_role(Role::TreeItem).name("Fruit").double_click();
    assert!(pear_shown(&mut ui));
}

#[test]
fn a_tree_without_rows_shows_the_applications_view() {
    let items: RwSignal<Vec<Item>> = signal(vec![]);
    let mut ui = TestApp::builder().size(300., 300.).mount(move || {
        tree(items, |i| i.name)
            .label(|i| i.name)
            .empty(|| label("Nothing to pick"))
    });
    ui.by_text("Nothing to pick").expect_visible();
    assert!(!ui.drawn_texts().contains(&"No items"));
    items.set(vec![Item {
        name: "Plum",
        children: vec![],
    }]);
    ui.run_until_idle();
    assert!(!ui.drawn_texts().contains(&"Nothing to pick"));
    assert!(ui.drawn_texts().contains(&"Plum"));
    items.set(vec![]);
    ui.run_until_idle();
    ui.by_text("Nothing to pick").expect_visible();
}

#[test]
fn a_remote_tree_shows_the_applications_loading_and_failed_views() {
    let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let out = asked.clone();
    let source = remote(move |_, reply: Reply<Item>| out.borrow_mut().push(reply));
    let mut ui = TestApp::builder().size(300., 300.).mount(move || {
        tree(source, |i| i.name)
            .label(|i| i.name)
            .loading(|| label("Fetching"))
            .failed(|message, retry| {
                vstack((
                    label(format!("Broke: {message}")),
                    button("Again").on_click(move || retry()),
                ))
            })
    });
    ui.run_until_idle();
    ui.by_text("Fetching").expect_visible();
    asked.borrow_mut().remove(0).fail("offline");
    ui.run_until_idle();
    ui.by_text("Broke: offline").expect_visible();
    ui.by_role(Role::Button).name("Again").click();
    ui.run_until_idle();
    assert_eq!(asked.borrow().len(), 1);
}

/// The recipe in crates/sagui/docs/tree.md for a search with the application's own filter.
#[test]
fn an_effect_starts_a_new_search_at_the_top() {
    let query = signal(String::new());
    let scroll = scroll_handle();
    let names: Vec<&'static str> = (0..40).map(|i| &*format!("Row {i:02}").leak()).collect();
    let items = signal(
        names
            .into_iter()
            .map(|name| Item {
                name,
                children: vec![],
            })
            .collect::<Vec<_>>(),
    );
    let mut ui = TestApp::builder().size(300., 200.).mount(move || {
        Effect::new(move || {
            query.with(|_| ());
            scroll.scroll_to_top();
        });
        tree(items, |i| i.name)
            .label(|i| i.name)
            .filter(move |i| i.name.contains(&query.get()))
            .scroll_handle(scroll)
    });
    scroll.scroll_to_bottom();
    ui.run_until_idle();
    assert!(scroll.offset().y > 0.);
    query.set("Row".into());
    ui.run_until_idle();
    assert_eq!(scroll.offset().y, 0.);
}

/// A reorderable tree waits for the release before it takes a press on a
/// selected row, so that the selection can be dragged.
#[test]
fn a_double_click_on_a_selected_branch_that_can_be_dragged_toggles_it_once() {
    let items = fruit();
    let open = signal(HashSet::new());
    let chosen = signal(HashSet::new());
    let mut ui = TestApp::builder().size(300., 300.).mount(move || {
        tree(items, |i| i.name)
            .children(|i| &i.children)
            .label(|i| i.name)
            .selected_many(chosen)
            .expanded(open)
            .on_reorder(|_| {})
            .expand_on_click()
    });
    ui.by_role(Role::TreeItem).name("Fruit").click();
    assert!(pear_shown(&mut ui));
    assert!(chosen.get().contains("Fruit"));
    // A click on the selected row toggles it too.
    ui.advance_time(std::time::Duration::from_secs(1));
    ui.by_role(Role::TreeItem).name("Fruit").click();
    assert!(!pear_shown(&mut ui));
    ui.advance_time(std::time::Duration::from_secs(1));
    ui.by_role(Role::TreeItem).name("Fruit").double_click();
    assert!(pear_shown(&mut ui), "toggled twice");
    assert_eq!(open.get().len(), 1);
}
