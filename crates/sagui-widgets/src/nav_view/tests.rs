//! The crate's own way in: a pane beside one view, with the selection outside.

use super::{nav_item, navigation_shell};
use crate::label;
use sagui_core::event::{Event, Key, Modifiers};
use sagui_core::geometry::Size;
use sagui_core::reactive::signal;
use sagui_core::tree::{UiTree, View};

fn frame(tree: &mut UiTree) {
    tree.process_reactive_updates();
    tree.layout(Size::new(1200.0, 600.0));
}

fn press(tree: &mut UiTree, key: Key) {
    tree.dispatch_event(&Event::KeyDown {
        key,
        modifiers: Modifiers::default(),
    });
    frame(tree);
}

#[test]
fn a_shell_shows_one_view_and_may_select_nothing() {
    let chosen = signal(None::<usize>);
    let asked = signal(Vec::new());
    let mut tree = UiTree::new();
    let root = tree.mount(|tree| {
        let items = vec![nav_item("Meters", label("")), nav_item("Lines", label(""))];
        navigation_shell(
            items,
            move |_| chosen.get(),
            move |item| asked.update(|asked| asked.push(item.title.eval())),
            label("The content"),
        )
        .footer_items(vec![nav_item("Settings", label(""))])
        .build(tree)
    });
    tree.set_root(root);
    frame(&mut tree);
    let selected = |tree: &UiTree| {
        let nodes = tree.semantics();
        let on = nodes.iter().filter(|n| n.node.is_selected() == Some(true));
        on.map(|n| n.name().to_owned()).collect::<Vec<_>>()
    };
    let content = |tree: &UiTree| tree.semantics().iter().any(|n| n.name() == "The content");
    assert!(selected(&tree).is_empty());
    assert!(content(&tree));

    // Nothing is selected, so the arrows start at the pane button.
    tree.set_focus(Some(root));
    frame(&mut tree);
    press(&mut tree, Key::Down);
    press(&mut tree, Key::Enter);
    press(&mut tree, Key::End);
    press(&mut tree, Key::Enter);
    assert_eq!(
        asked.get_untracked(),
        ["Meters", "Settings"],
        "footer items count after"
    );
    assert!(selected(&tree).is_empty(), "only the owner selects");

    chosen.set(Some(1));
    frame(&mut tree);
    assert_eq!(selected(&tree), ["Lines"]);
    // The chosen one is asked for again: a router may be deeper than it.
    tree.set_focus(None);
    tree.set_focus(Some(root));
    frame(&mut tree);
    press(&mut tree, Key::Enter);
    assert_eq!(asked.get_untracked(), ["Meters", "Settings", "Lines"]);
    assert!(content(&tree));

    chosen.set(Some(9));
    frame(&mut tree);
    assert!(selected(&tree).is_empty());
}
