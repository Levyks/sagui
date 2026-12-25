//! `.immutable_rows()` on list and table: the filter and the search are asked
//! about new keys only, and `.shown_into(..)` counts what they leave.
#![cfg(feature = "headless")]

use sagui::{headless::TestApp, prelude::*};
use std::{cell::RefCell, rc::Rc};

type Line = (u32, &'static str);

/// Which keys the filter was asked about since the last call.
fn taken(asked: &Rc<RefCell<Vec<u32>>>) -> Vec<u32> {
    asked.take()
}

fn run(table_rows: bool) {
    let lines = signal(vec![(1, "apple"), (2, "banana"), (3, "apricot")]);
    let text = signal(String::new());
    let least = signal(0u32);
    let shown = signal(0usize);
    let asked = Rc::new(RefCell::new(Vec::new()));
    let seen = asked.clone();
    let keep = move |line: &Line| {
        seen.borrow_mut().push(line.0);
        line.0 >= least.get()
    };
    let mut ui = TestApp::builder().mount(move || {
        if table_rows {
            table(lines, |line: &Line| line.0)
                .columns([Column::text("Name", |line: &Line| line.1)])
                .filter(keep)
                .filter_text(text)
                .immutable_rows()
                .shown_into(shown)
                .boxed()
        } else {
            list(lines, |line: &Line| line.0)
                .label(|line| line.1)
                .filter(keep)
                .filter_text(text)
                .immutable_rows()
                .shown_into(shown)
                .boxed()
        }
    });
    ui.run_until_idle();
    assert_eq!(taken(&asked), [1, 2, 3]);
    assert_eq!(shown.get(), 3);

    lines.update(|lines| lines.push((4, "avocado")));
    ui.run_until_idle();
    assert_eq!(taken(&asked), [4], "a write asks about the new key only");
    assert_eq!(shown.get(), 4);

    text.set("ap".into());
    ui.run_until_idle();
    assert_eq!(shown.get(), 2);
    assert!(!ui.drawn_texts().contains(&"banana"));

    taken(&asked);
    text.set("apr".into());
    ui.run_until_idle();
    assert_eq!(
        taken(&asked),
        [1, 3],
        "a longer text asks about matches only"
    );
    assert_eq!(shown.get(), 1);

    text.set(String::new());
    ui.run_until_idle();
    taken(&asked);
    least.set(3);
    ui.run_until_idle();
    assert_eq!(taken(&asked), [1, 2, 3, 4], "a signal the filter reads");
    assert_eq!(shown.get(), 2);

    // A key that left is forgotten, and asked about again when it comes back.
    lines.update(|lines| {
        lines.retain(|line| line.0 != 4);
    });
    ui.run_until_idle();
    assert!(taken(&asked).is_empty());
    lines.update(|lines| lines.push((4, "avocado")));
    ui.run_until_idle();
    assert_eq!(taken(&asked), [4]);
    assert_eq!(shown.get(), 2);
}

#[test]
fn a_table_remembers_matches() {
    run(true);
}

#[test]
fn a_list_remembers_matches() {
    run(false);
}
