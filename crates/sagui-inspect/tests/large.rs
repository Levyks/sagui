//! Large windows. The times are generous, since tests run in debug builds side by side.
#![cfg(all(feature = "engine", debug_assertions))]
use sagui::core::tree::UiTree;
use sagui::prelude::*;
use sagui_inspect::engine::{details, outline, settle, without_secrets};
use sagui_inspect::problems;
use std::time::Instant;

fn many(n: i32) -> UiTree {
    let mut tree = UiTree::new();
    let root = tree.mount(|tree| {
        scroll_viewer(for_each((0..n).collect::<Vec<i32>>(), |_, i| {
            button(format!("Button {i}"))
        }))
        .build(tree)
    });
    tree.set_root(root);
    tree.layout(Size::new(600., 400.));
    settle(&mut tree);
    tree
}

/// Against one pass over what all widgets mean, which nothing here can do without.
#[test]
fn a_window_with_ten_thousand_buttons_is_read_quickly() {
    let mut tree = many(10_000);
    let time = |f: &mut dyn FnMut()| {
        // The best of three, since other tests run at the same time.
        (0..3)
            .map(|_| {
                let start = Instant::now();
                f();
                start.elapsed()
            })
            .min()
            .unwrap()
    };
    let pass = time(&mut || drop(tree.semantics()));
    let whole = time(&mut || drop(details(&tree, "Button 9000").unwrap()));
    let found = time(&mut || drop(problems::all(&tree, None)));
    let hidden = time(&mut || without_secrets(&mut tree, |_| ()));
    println!("one pass {pass:?}, details {whole:?}, problems {found:?}, hiding {hidden:?}");
    assert!(
        hidden < pass * 4,
        "hiding passwords takes {hidden:?}, one pass {pass:?}"
    );
    assert!(
        whole < pass * 2,
        "details take {whole:?}, one pass {pass:?}"
    );
    assert!(
        found < pass * 3,
        "problems take {found:?}, one pass {pass:?}"
    );
}

#[test]
fn an_answer_has_an_end() {
    let tree = many(10_000);
    let items = outline(&tree, None, false);
    assert!(items.len() < 5100, "{}", items.len());
    let last = items.last().unwrap();
    assert_eq!(last.kind, "more");
    assert!(last.name.contains("left out"), "{}", last.name);
}
