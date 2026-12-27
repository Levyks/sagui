//! Reading and using an application, without a window.
#![cfg(all(feature = "engine", debug_assertions))]
use sagui::core::render::RenderList;
use sagui::core::tree::UiTree;
use sagui::prelude::*;
use sagui_inspect::engine::{act, details, differences, find, outline, settle};
use sagui_inspect::problems::{self, Pixels};
use sagui_inspect::protocol::{Action, Item, Problem};

/// A mounted and laid out page. The harness of `sagui-headless` keeps its tree to itself.
struct App {
    tree: UiTree,
}

fn app<V: View + 'static>(width: f64, height: f64, f: impl FnOnce() -> V + 'static) -> App {
    let mut tree = UiTree::new();
    let root = tree.mount(|tree| f().build(tree));
    tree.set_root(root);
    tree.layout(Size::new(width, height));
    tree.paint(&mut RenderList::new());
    settle(&mut tree);
    App { tree }
}

fn named<'a>(items: &'a [Item], name: &str) -> &'a Item {
    items
        .iter()
        .find(|i| i.name == name)
        .unwrap_or_else(|| panic!("no {name:?} in {items:#?}"))
}

fn kinds(problems: &[Problem]) -> Vec<&str> {
    problems.iter().map(|p| p.kind.as_str()).collect()
}

/// The line is the one in the application, however deep in sagui the widget is made.
#[test]
fn widgets_know_the_line_that_made_them() {
    macro_rules! check {
        ($($made:expr),+ $(,)?) => {$({
            let line = line!();
            let ui = app(600., 400., move || $made);
            let items = outline(&ui.tree, None, true);
            let wanted = format!("tests/engine.rs:{line}");
            assert!(
                items.iter().any(|i| i.source.as_deref().is_some_and(|s| s.replace('\\', "/").ends_with(&wanted))),
                "{}: {:?}",
                stringify!($made),
                items.iter().map(|i| (&i.widget, &i.source)).collect::<Vec<_>>()
            );
        })+};
    }
    check!(button("a"));
    check!(text("a"));
    check!(label("a"));
    check!(checkbox("a", signal(false)));
    check!(text_box(signal(String::new())));
    check!(password_box(signal(String::new())));
    check!(numeric_up_down(signal(1.0)));
    check!(slider(signal(1.0), 0.0, 5.0));
    check!(progress_bar(0.5));
    check!(separator());
    check!(spacer());
    check!(card(text("a")));
    check!(col![text("a")]);
    check!(row![text("a")]);
    check!(stack![text("a")]);
    check!(expander("a", signal(true), text("b")));
    check!(date_picker(signal(None::<SimpleDate>)));
    check!(show(true, text("a")));
    check!(select(signal(vec!["a", "b"]), |s| *s).selected(signal(None)));
    check!(list(vec!["a", "b"], |s| *s).label(|s| s));
    check!(table(vec!["a", "b"], |s| *s).columns([Column::text("a", |s: &&str| s)]));
    check!(tree(signal(vec!["a", "b"]), |s| *s).label(|s| s));
    check!(segmented(vec!["a", "b"], signal("a")));
}

#[test]
fn rows_with_the_same_key_are_a_problem() {
    let rows = signal(vec![(1, "a"), (1, "b")]);
    let ui = app(300., 200., move || list(rows, |r| r.0).label(|r| r.1));
    let found = problems::all(&ui.tree, None);
    assert_eq!(kinds(&found), ["same_key"]);
    assert_eq!(found[0].what, "rows 0 and 1 of the list have the same key");
    assert!(found[0].source.as_ref().unwrap().contains("engine.rs"));
    drop(ui);
    assert!(sagui::core::diagnostics::mistakes::all().is_empty());
}

#[test]
fn a_widget_is_found_by_name_kind_place_and_id() {
    let ui = app(600., 400., || {
        col![
            button("Save"),
            row![text("Danger"), button("Delete")],
            button("Delete").accessible_label("Delete all"),
            checkbox("Loud", signal(true)),
        ]
    });
    let tree = &ui.tree;
    let items = outline(tree, None, false);
    let id = |name: &str| named(&items, name).id.clone();
    assert_eq!(find(tree, "Save").unwrap().target(), id("Save"));
    assert_eq!(find(tree, "button Save").unwrap().target(), id("Save"));
    assert_eq!(find(tree, "button \"Save\"").unwrap().target(), id("Save"));
    assert_eq!(find(tree, &id("Loud")).unwrap().target(), id("Loud"));
    // An exact name wins over one that only begins the same.
    assert_eq!(find(tree, "Delete").unwrap().target(), id("Delete"));
    let wrong = find(tree, "Sav button").unwrap_err();
    assert!(wrong.contains("Nothing matches"), "{wrong}");
    assert!(find(tree, "#9999").is_err());
}

#[test]
fn several_matches_are_listed_and_not_guessed() {
    let ui = app(600., 400., || {
        col![
            text("First"),
            button("Go"),
            text("Second"),
            button("Go").enabled(false),
        ]
    });
    let wrong = find(&ui.tree, "Go").unwrap_err();
    assert!(wrong.starts_with("2 widgets match"), "{wrong}");
    // With what tells them apart.
    let lines: Vec<&str> = wrong.lines().collect();
    assert!(lines[1].contains("after \"First\""), "{wrong}");
    assert!(lines[2].contains("disabled"), "{wrong}");
    assert!(lines[2].contains("after \"Second\""), "{wrong}");
    assert!(lines[2].contains("engine.rs:"), "{wrong}");
}

#[test]
fn acting_goes_through_the_input_of_the_application() {
    let clicks = signal(0);
    let name = signal(String::from("old"));
    let mut ui = app(600., 400., move || {
        col![
            text_box(name).label("Name"),
            button("Save").on_click(move || clicks.update(|n| *n += 1)),
            button("Locked")
                .enabled(false)
                .on_click(move || clicks.update(|n| *n += 100)),
            text(move || format!("Saved {} times", clicks.get())),
        ]
    });
    let before = outline(&ui.tree, None, false);
    let fill = Action::Fill { text: "Ada".into() };
    act(&mut ui.tree, Some("Name"), &fill).unwrap();
    act(&mut ui.tree, Some("Save"), &Action::Click).unwrap();
    settle(&mut ui.tree);
    assert_eq!(name.get(), "Ada");
    assert_eq!(clicks.get(), 1);
    let said = differences(&before, &outline(&ui.tree, None, false)).join("\n");
    assert!(said.contains("Saved 1 times"), "{said}");
    assert!(said.contains("Ada"), "{said}");
    // Says so instead of pretending.
    assert!(act(&mut ui.tree, Some("Locked"), &Action::Click).is_err());
    assert_eq!(clicks.get(), 1);
}

/// Not in the tree, the details or the changes, and it cannot be found by guessing it.
#[test]
fn a_password_is_never_told() {
    let word = signal(String::from("hunter2"));
    let mut ui = app(600., 400., move || {
        col![password_box(word).label("Password"), text("Below")]
    });
    let before = outline(&ui.tree, None, true);
    let told = |what: String| assert!(!what.contains("hunter"), "{what}");
    told(format!("{before:?}"));
    told(format!("{:?}", details(&ui.tree, "Password").unwrap()));
    assert!(find(&ui.tree, "hunter2").is_err());
    let fill = Action::Fill {
        text: "hunter3".into(),
    };
    act(&mut ui.tree, Some("Password"), &fill).unwrap();
    settle(&mut ui.tree);
    assert_eq!(word.get(), "hunter3");
    let after = outline(&ui.tree, None, true);
    told(format!("{:?}", differences(&before, &after)));
    told(format!("{:?}", problems::all(&ui.tree, None)));
}

#[test]
fn a_covered_button_is_not_pressed() {
    let clicks = signal(0);
    let mut ui = app(300., 200., move || {
        stack![
            button("Under")
                .on_click(move || clicks.set(1))
                .size(300, 200),
            button("Over").size(300, 200),
        ]
    });
    assert!(act(&mut ui.tree, Some("Under"), &Action::Click).is_err());
    assert_eq!(clicks.get(), 0);
    assert!(kinds(&problems::all(&ui.tree, None)).contains(&"covered"));
}

#[test]
fn what_is_scrolled_away_is_brought_into_view() {
    let clicked = signal(None);
    let mut ui = app(300., 200., move || {
        scroll_viewer(for_each((0..60).collect::<Vec<i32>>(), move |_, i| {
            let i = *i;
            button(format!("Row {i}")).on_click(move || clicked.set(Some(i)))
        }))
    });
    act(&mut ui.tree, Some("Row 55"), &Action::Click).unwrap();
    assert_eq!(clicked.get(), Some(55));
    // A list that scrolls is no problem.
    assert_eq!(kinds(&problems::all(&ui.tree, None)), Vec::<&str>::new());
}

#[test]
fn details_say_why_a_widget_has_its_size() {
    let ui = app(600., 400., || {
        col![button("Fixed").width(200), button("Own")]
    });
    let all = |name: &str| {
        let d = details(&ui.tree, name).unwrap();
        d.sections
            .into_iter()
            .flat_map(|(_, lines)| lines)
            .collect::<Vec<_>>()
    };
    let width = |name: &str| {
        all(name)
            .into_iter()
            .find(|(what, _)| what == "width")
            .unwrap()
            .1
    };
    assert_ne!(width("Fixed"), width("Own"));
    assert!(width("Fixed").contains("200"), "{}", width("Fixed"));
}

#[test]
fn a_good_page_has_no_problems() {
    let ui = app(600., 400., || {
        col![
            text("Settings").title(),
            text_box(signal(String::new())).label("Name"),
            checkbox("Loud", signal(true)),
            row![spacer(), button("Save").primary()],
        ]
        .gap(12)
        .padding(16)
    });
    let found = problems::all(&ui.tree, None);
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn text_that_is_wider_than_its_widget_is_a_problem() {
    let ui = app(600., 400., || {
        text("A sentence that is far too long for so little room").width(80)
    });
    let found = problems::all(&ui.tree, None);
    assert_eq!(kinds(&found), ["outside"], "{found:#?}");
    let source = found[0].source.as_deref().unwrap();
    assert!(source.contains("engine.rs"), "{source}");
}

#[test]
fn a_control_too_narrow_for_its_parts_is_a_problem() {
    let ui = app(600., 400., || {
        segmented(["Day", "Week", "Month"], signal("Day")).width(20)
    });
    let found = problems::all(&ui.tree, None);
    assert!(!found.is_empty());
    // Once, and not as something that sticks out of itself.
    assert!(found.iter().all(|p| p.kind != "overflow"), "{found:#?}");
}

#[test]
fn text_with_more_lines_than_its_widget_has_room_for_is_a_problem() {
    let ui = app(600., 400., || {
        col![
            text("A sentence that needs several lines here")
                .wrap()
                .width(100)
                .frame_height(16),
            text("Next"),
        ]
    });
    let found = problems::all(&ui.tree, None);
    assert!(kinds(&found).contains(&"outside"), "{found:#?}");
}

#[test]
fn text_that_the_window_cuts_off_is_a_problem() {
    let ui = app(200., 400., || {
        col![text("A sentence that is far too long for so little room")]
    });
    let found = problems::all(&ui.tree, None);
    assert!(kinds(&found).contains(&"cut_off"), "{found:#?}");
}

#[test]
fn a_control_without_a_name_is_a_problem() {
    let ui = app(600., 400., || col![text_box(signal(String::new()))]);
    assert_eq!(kinds(&problems::all(&ui.tree, None)), ["unnamed"]);
}

#[test]
fn a_control_outside_of_the_window_is_a_problem() {
    let ui = app(300., 200., || {
        col![spacer().height(260).flex(0), button("Save")]
    });
    let found = problems::all(&ui.tree, None);
    assert!(
        found
            .iter()
            .any(|p| p.widget.contains("Save") && p.kind == "unreachable"),
        "{found:#?}"
    );
}

/// Every pixel of the page has this colour.
fn ground(r: u8, g: u8, b: u8) -> Pixels {
    Pixels {
        width: 600,
        height: 400,
        scale: 1.0,
        rgba: [r, g, b, 255].repeat(600 * 400),
    }
}

/// An application that picks its own colours by the system must not be shown in the wrong
/// ones.
#[test]
fn the_tried_mode_is_what_the_system_says() {
    let seen = signal(false);
    let mut ui = app(300., 200., move || {
        let dark = sagui::core::host::system_dark();
        Effect::new(move || seen.set(dark.get()));
        text("Hello")
    });
    // As an application does that did not choose a mode.
    ui.tree.set_theme_mode(ThemeMode::System);
    ui.tree.set_system_dark(Some(true));
    settle(&mut ui.tree);
    let own = ui.tree.theme().dark;
    assert!(seen.get());
    ui.tree.try_dark(Some(false));
    settle(&mut ui.tree);
    assert!(!seen.get() && !ui.tree.theme().dark);
    ui.tree.try_dark(None);
    settle(&mut ui.tree);
    assert!(seen.get());
    assert_eq!(ui.tree.theme().dark, own);
}

#[test]
fn contrast_is_measured_against_what_is_drawn() {
    let ui = app(600., 400., || text("Hint").color(Color::rgb(200, 200, 200)));
    let on = |pixels| {
        problems::all(&ui.tree, Some(&pixels))
            .iter()
            .map(|p| p.kind.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(on(ground(255, 255, 255)), ["contrast"]);
    assert!(on(ground(20, 20, 20)).is_empty());
}

#[test]
fn a_part_that_only_moved_up_is_not_called_another() {
    let part = |id: &str, name: &str| Item {
        id: id.into(),
        kind: "button".into(),
        name: name.into(),
        ..Item::default()
    };
    let three = [
        part("#1/chip:0", "Remove a"),
        part("#1/chip:1", "Remove b"),
        part("#1/chip:2", "Remove c"),
    ];
    let two = [part("#1/chip:0", "Remove b"), part("#1/chip:1", "Remove c")];
    assert_eq!(differences(&three, &two), ["gone: button \"Remove a\""]);
    assert_eq!(
        differences(&two, &three),
        ["new: button \"Remove a\"  #1/chip:0"]
    );
    // One that has another name now is the same one.
    let other = [part("#1/chip:0", "Remove b"), part("#1/chip:1", "Remove d")];
    assert_eq!(
        differences(&two, &other),
        ["button \"Remove d\" #1/chip:1: was button \"Remove c\""]
    );
}

#[test]
fn what_a_field_shows_beside_its_text_is_told_but_no_password() {
    let ui = app(600., 400., || {
        col![
            text_input(signal(String::from("Ada")))
                .label("Name")
                .hint("As in the passport")
                .max_length(12)
                .show_count(),
            text_input(signal(String::new()))
                .label("City")
                .placeholder("Anywhere")
                .required(),
            password_box(signal(String::from("hunter2"))).label("Secret"),
        ]
    });
    let mut tree = ui.tree;
    settle(&mut tree);
    let items = outline(&tree, None, false);
    let line = |name: &str| named(&items, name).line();
    assert!(
        line("Name").contains("hint: \"As in the passport\""),
        "{}",
        line("Name")
    );
    assert!(line("Name").contains("shows \"3/12\""), "{}", line("Name"));
    assert!(
        line("City").ends_with("shows \"Anywhere\")"),
        "{}",
        line("City")
    );
    act(&mut tree, Some("Show password"), &Action::Click)
        .or_else(|_| act(&mut tree, Some("button Show"), &Action::Click))
        .unwrap();
    settle(&mut tree);
    let all = format!("{:?}", outline(&tree, None, true));
    assert!(!all.contains("hunter"), "{all}");
}
