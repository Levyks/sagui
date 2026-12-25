//! A press that ends an edit lands on the row that was pressed, wherever the
//! commit sorts it, and on nothing if the commit filters it away.
#![cfg(feature = "headless")]
use sagui::{
    core::accesskit::Role, core::event::Key, core::event::Modifiers, core::geometry::Point,
    headless::TestApp, headless::TestHarness, prelude::*,
};
use std::{cell::RefCell, collections::HashSet, rc::Rc};

#[derive(Clone)]
struct Person(u32, String);

type People = RwSignal<Vec<Person>>;

fn people() -> People {
    signal(
        ["Ada", "Bob", "Cyd", "Dee"]
            .iter()
            .enumerate()
            .map(|(i, name)| Person(i as u32, name.to_string()))
            .collect(),
    )
}

/// The name, editable. An empty one is refused.
fn name(people: People) -> Column<Person> {
    Column::text("Name", |p: &Person| &p.1).editor(move |p| {
        let id = p.0;
        let text = signal(p.1.clone());
        CellEditor::new(text_input(text).accessible_label("Edit"))
            .validate(move || match text.with(String::is_empty) {
                true => Err("Enter a name".into()),
                false => Ok(()),
            })
            .on_commit(move || {
                people.update(|all| {
                    all.iter_mut().find(|p| p.0 == id).unwrap().1 = text.get();
                })
            })
    })
}

fn city(p: &Person) -> String {
    format!("City {}", p.0)
}

/// Sorts by name and starts to rename Ada to `to`, which moves the row last.
fn rename_ada(ui: &mut TestHarness, to: &str) {
    ui.by_role(Role::ColumnHeader).name("Name").click();
    ui.row("Ada").cell("Ada").double_click();
    ui.press_key(Key::Char('a'), Modifiers::CTRL);
    if to.is_empty() {
        ui.press_key(Key::Backspace, Modifiers::empty());
    } else {
        ui.type_text(to);
    }
}

/// Where Cyd's city is: a cell that edits nothing.
fn cyd(ui: &mut TestHarness) -> Point {
    ui.row("Cyd").cell("City 2").center()
}

#[test]
fn selects_the_row_that_was_pressed() {
    let people = people();
    let selected = signal(None);
    let mut ui = TestApp::builder().mount(move || {
        table(people, |p: &Person| p.0)
            .columns([name(people), Column::computed("City", city)])
            .selected(selected)
    });
    rename_ada(&mut ui, "Czz");
    let at = cyd(&mut ui);
    ui.click_at(at);
    assert_eq!(people.get()[0].1, "Czz");
    assert_eq!(selected.get(), Some(2));
}

#[test]
fn ticks_the_row_that_was_pressed() {
    let people = people();
    let picked = signal(HashSet::new());
    let mut ui = TestApp::builder().mount(move || {
        table(people, |p: &Person| p.0)
            .columns([Column::check(), name(people)])
            .selected_many(picked)
    });
    rename_ada(&mut ui, "Czz");
    // The double click that started the edit ticked Ada.
    picked.set(HashSet::new());
    let row = ui.row("Cyd").cell("Cyd").center();
    // The box is at the left edge.
    ui.click_at(Point::new(20.0, row.y));
    assert_eq!(picked.get(), HashSet::from([2]));
}

#[test]
fn opens_the_menu_of_the_row_that_was_pressed() {
    let people = people();
    let asked = Rc::new(RefCell::new(Vec::new()));
    let seen = asked.clone();
    let mut ui = TestApp::builder().mount(move || {
        table(people, |p: &Person| p.0)
            .columns([name(people), Column::computed("City", city)])
            .row_menu(move |p: &Person| {
                seen.borrow_mut().push(p.0);
                vec![MenuItem::action("Delete", |_| {})]
            })
    });
    rename_ada(&mut ui, "Czz");
    let at = cyd(&mut ui);
    ui.right_click_at(at);
    assert_eq!(*asked.borrow(), [2]);
}

#[test]
fn drags_the_row_that_was_pressed() {
    let people = people();
    let moves = Rc::new(RefCell::new(Vec::new()));
    let seen = moves.clone();
    let mut ui = TestApp::builder().mount(move || {
        table(people, |p: &Person| p.0)
            .columns([name(people), Column::computed("City", city)])
            .on_reorder(move |m: Reorder<u32>| seen.borrow_mut().push(m.moved))
            .reorder_in_any_view(true)
    });
    rename_ada(&mut ui, "Czz");
    let from = cyd(&mut ui);
    let to = ui.row("Dee").cell("City 3").center();
    ui.drag(from, to);
    assert_eq!(*moves.borrow(), [vec![2]]);
}

#[test]
fn a_double_click_edits_the_row_that_was_pressed() {
    let people = people();
    let mut ui =
        TestApp::builder().mount(move || table(people, |p: &Person| p.0).columns([name(people)]));
    rename_ada(&mut ui, "Czz");
    let at = ui.row("Cyd").cell("Cyd").center();
    ui.double_click_at(at);
    ui.input("Edit").expect_value("Cyd");
}

#[test]
fn tab_edits_the_row_that_was_next() {
    let people = people();
    let mut ui =
        TestApp::builder().mount(move || table(people, |p: &Person| p.0).columns([name(people)]));
    rename_ada(&mut ui, "Czz");
    ui.press_key(Key::Tab, Modifiers::empty());
    ui.input("Edit").expect_value("Bob");
}

#[test]
fn does_nothing_when_the_commit_filters_the_row_away() {
    let people = people();
    let selected = signal(None);
    let mut ui = TestApp::builder().mount(move || {
        table(people, |p: &Person| p.0)
            .columns([name(people), Column::computed("City", city)])
            .filter(move |p: &Person| {
                // Renaming Ada to Zed hides Cyd.
                p.0 != 2 || people.with(|all| all[0].1 != "Zed")
            })
            .selected(selected)
    });
    ui.row("Ada").cell("Ada").double_click();
    ui.press_key(Key::Char('a'), Modifiers::CTRL);
    ui.type_text("Zed");
    selected.set(None);
    let at = cyd(&mut ui);
    ui.click_at(at);
    assert_eq!(selected.get(), None);
}

#[test]
fn a_refused_commit_keeps_the_editor_and_drops_the_press() {
    let people = people();
    let selected = signal(None);
    let mut ui = TestApp::builder().mount(move || {
        table(people, |p: &Person| p.0)
            .columns([name(people), Column::computed("City", city)])
            .selected(selected)
    });
    rename_ada(&mut ui, "");
    let before = selected.get();
    let at = cyd(&mut ui);
    ui.click_at(at);
    assert_eq!(selected.get(), before);
    assert_eq!(people.get()[0].1, "Ada");
    ui.input("Edit").expect_focused();
    ui.expect_text("Enter a name");
}

#[test]
fn folds_the_group_whose_header_was_pressed() {
    let people = people();
    let mut ui = TestApp::builder().mount(move || {
        table(people, |p: &Person| p.0)
            .columns([name(people), Column::computed("City", city)])
            .group_by(|p: &Person| format!("Group {}", &p.1[..1]))
    });
    ui.row("Ada").cell("Ada").double_click();
    ui.press_key(Key::Char('a'), Modifiers::CTRL);
    ui.type_text("Czz");
    // Ada joins the C group, so the group A header goes and the rest move up.
    let at = ui.by_text("Group D").center();
    ui.click_at(at);
    ui.expect_text("Cyd");
    assert!(!ui.dump().contains("City 3"), "Dee's group is still open");
}

#[test]
fn opens_the_detail_of_the_row_that_was_pressed() {
    let people = people();
    let mut ui = TestApp::builder().mount(move || {
        table(people, |p: &Person| p.0)
            .columns([name(people)])
            .detail(|row: Row<Person>| text(move || row.with(|p| format!("About {}", p.0))))
    });
    rename_ada(&mut ui, "Czz");
    let row = ui.row("Cyd").cell("Cyd").center();
    ui.click_at(Point::new(20.0, row.y));
    ui.expect_text("About 2");
}
