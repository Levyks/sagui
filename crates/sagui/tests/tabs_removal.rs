//! Where the selection goes when the selected tab goes away.
#![cfg(feature = "headless")]
use sagui::{headless::TestHarness, prelude::*, widgets::TabItem};

fn items(names: &[&'static str]) -> Vec<TabItem> {
    names
        .iter()
        .map(|&name| {
            tab_factory_item(name, name, move |tree| {
                label(format!("Page {name}")).build(tree)
            })
        })
        .collect()
}

struct Plain {
    ui: TestHarness,
    names: RwSignal<Vec<&'static str>>,
    selected: RwSignal<usize>,
}

fn plain(at: usize) -> Plain {
    let names = signal(vec!["A", "B", "C", "D"]);
    let selected = signal(at);
    let ui = TestHarness::new(tab_control(selected, move || items(&names.get())))
        .with_size(500.0, 200.0);
    Plain {
        ui,
        names,
        selected,
    }
}

impl Plain {
    #[track_caller]
    fn without(&mut self, gone: &[&str], page: &str) {
        self.names.update(|n| n.retain(|n| !gone.contains(n)));
        self.ui.pump_frame();
        self.ui.expect_text(&format!("Page {page}"));
        let at = self.names.get().iter().position(|&n| n == page);
        assert_eq!(Some(self.selected.get()), at);
    }
}

#[test]
fn the_tab_that_took_its_place_is_selected() {
    plain(1).without(&["B"], "C");
    plain(0).without(&["A"], "B");
    // At the end there is none after it.
    plain(3).without(&["D"], "C");
    // Several at once: the nearest one left after it, else before it.
    plain(1).without(&["B", "C"], "D");
    plain(2).without(&["C", "D"], "B");
    plain(2).without(&["A", "C"], "D");
}

#[test]
fn another_tab_going_away_keeps_the_selected_one() {
    plain(2).without(&["A"], "C");
    plain(2).without(&["D"], "C");
}

#[test]
fn a_disabled_tab_is_passed_over() {
    let names = signal(vec!["A", "B", "C", "D"]);
    let selected = signal(1);
    let tabs = tab_control(selected, move || {
        items(&names.get())
            .into_iter()
            .zip(names.get())
            .map(|(item, name)| item.enabled(name != "C"))
            .collect::<Vec<_>>()
    });
    let mut ui = TestHarness::new(tabs).with_size(500.0, 200.0);
    names.update(|n| n.retain(|&n| n != "B"));
    ui.pump_frame();
    ui.expect_text("Page D");
}

#[test]
fn a_selection_the_application_makes_in_the_same_update_wins() {
    let mut a = plain(1);
    a.names.update(|n| n.retain(|&n| n != "B"));
    a.selected.set(2);
    a.ui.pump_frame();
    a.ui.expect_text("Page D");
    assert_eq!(a.selected.get(), 2);
}

fn keyed(at: u32) -> (TestHarness, RwSignal<Vec<u32>>, RwSignal<Option<u32>>) {
    let rows = signal(vec![1u32, 2, 3, 4]);
    let selected = signal(Some(at));
    let tabs = keyed_tabs(
        rows,
        selected,
        |r| *r,
        |r| format!("Tab {r}"),
        |id| label(format!("Page {id}")),
    );
    (
        TestHarness::new(tabs).with_size(500.0, 200.0),
        rows,
        selected,
    )
}

#[test]
fn keyed_tabs_select_the_tab_that_took_its_place() {
    for (at, gone, next) in [(2, 2, 3), (4, 4, 3), (1, 1, 2)] {
        let (mut ui, rows, selected) = keyed(at);
        rows.update(|r| r.retain(|&r| r != gone));
        ui.pump_frame();
        assert_eq!(selected.get(), Some(next), "without {gone}");
        ui.expect_text(&format!("Page {next}"));
    }
    let (mut ui, rows, selected) = keyed(2);
    rows.update(|r| r.retain(|&r| r != 2));
    selected.set(Some(4));
    ui.pump_frame();
    assert_eq!(selected.get(), Some(4));
    ui.expect_text("Page 4");
}

#[test]
fn tabs_that_are_cloned_from_static_items_are_followed_too() {
    let all: Vec<TabItem> = ["A", "B", "C"]
        .map(|n| tab_item(n, label(format!("Page {n}"))))
        .into_iter()
        .collect();
    let keep = signal(vec![0usize, 1, 2]);
    let selected = signal(1);
    let tabs = tab_control(selected, move || {
        keep.get()
            .into_iter()
            .map(|i| all[i].clone())
            .collect::<Vec<_>>()
    });
    let mut ui = TestHarness::new(tabs).with_size(500.0, 200.0);
    keep.set(vec![0, 2]);
    ui.pump_frame();
    ui.expect_text("Page C");
    assert_eq!(selected.get(), 1);
}
