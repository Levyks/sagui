#![cfg(feature = "headless")]
use sagui::{
    core::{
        accesskit::Role,
        event::{Key, Modifiers},
        geometry::Point,
    },
    headless::TestApp,
    prelude::*,
    widgets::{Query, Reply, remote},
};
use std::{borrow::Cow, cell::Cell, cell::RefCell, collections::VecDeque, rc::Rc, time::Duration};

const NONE: Modifiers = Modifiers::empty();

fn countries() -> RwSignal<Vec<&'static str>> {
    signal(vec!["Austria", "Brazil", "Canada", "Chile", "São Tomé"])
}

fn options(ui: &mut TestApp) -> Vec<String> {
    ui.semantics()
        .into_iter()
        .filter(|node| node.node.role() == Role::ListBoxOption)
        .map(|node| node.name().to_owned())
        .collect()
}

fn expanded(ui: &mut TestApp) -> bool {
    ui.by_role(Role::ComboBox).resolve().node.is_expanded() == Some(true)
}

fn single(value: RwSignal<Option<&'static str>>) -> TestApp {
    TestApp::builder().size(320, 480).mount(move || {
        select_of(countries())
            .field_label("Country")
            .placeholder("Pick one")
            .selected(value)
    })
}

#[test]
fn keys_open_choose_and_close_it() {
    let value = signal(None);
    let mut ui = single(value);
    ui.expect_text("Pick one");
    ui.press_key(Key::Tab, NONE);
    ui.press_key(Key::Down, NONE);
    assert!(expanded(&mut ui));
    ui.press_key(Key::Down, NONE);
    ui.press_key(Key::Enter, NONE);
    assert_eq!(value.get(), Some("Brazil"));
    assert!(!expanded(&mut ui));
    ui.select("Country").expect_value("Brazil");

    for (key, modifiers) in [
        (Key::Enter, NONE),
        (Key::F(4), NONE),
        (Key::Down, Modifiers::ALT),
    ] {
        ui.press_key(key, modifiers);
        assert!(expanded(&mut ui), "{key:?}");
        ui.press_key(Key::Escape, NONE);
        assert!(!expanded(&mut ui), "{key:?}");
    }
    // Space opens, moves nothing, and a second Space chooses.
    ui.press_key(Key::Space, NONE);
    ui.press_key(Key::End, NONE);
    ui.press_key(Key::Tab, NONE);
    assert!(!expanded(&mut ui));
    assert_eq!(value.get(), Some("Brazil"), "Tab commits nothing");
}

#[test]
fn typing_opens_at_the_matching_item_and_moves_while_open() {
    let value = signal(None);
    let mut ui = single(value);
    ui.press_key(Key::Tab, NONE);
    ui.type_text("c");
    assert!(expanded(&mut ui));
    assert_eq!(value.get(), None);
    ui.press_key(Key::Enter, NONE);
    assert_eq!(value.get(), Some("Canada"));

    ui.advance_time(Duration::from_secs(2));
    ui.press_key(Key::Enter, NONE);
    ui.type_text("b");
    ui.press_key(Key::Enter, NONE);
    assert_eq!(value.get(), Some("Brazil"));
}

#[test]
fn pointer_opens_toggles_and_dismisses() {
    let value = signal(None);
    let mut ui = single(value);
    let field = ui.by_role(Role::ComboBox).resolve().bounds;
    ui.click_at(field.center());
    assert!(expanded(&mut ui));
    ui.click_at(field.center());
    assert!(!expanded(&mut ui), "a press on the field closes it");
    ui.click_at(field.center());
    ui.click_at(Point::new(10., 470.));
    assert!(!expanded(&mut ui));
    ui.click_at(field.center());
    assert!(expanded(&mut ui), "one press opens after an outside press");
    ui.select("Country").choose("Chile");
    assert_eq!(value.get(), Some("Chile"));
}

#[test]
fn disabled_items_cannot_be_chosen_by_any_route() {
    let value = signal(None);
    let mut ui = TestApp::builder().size(320, 480).mount(|| {
        select_of(countries())
            .disabled_if(|c| *c == "Brazil")
            .accessible_label("Country")
            .selected(value)
    });
    ui.select("Country").open();
    ui.by_role(Role::ListBoxOption)
        .name("Brazil")
        .expect_disabled();
    let at = ui.by_role(Role::ListBoxOption).name("Brazil").bounds();
    ui.click_at(at.center());
    assert_eq!(value.get(), None);
    assert!(expanded(&mut ui));
    ui.press_key(Key::Home, NONE);
    ui.press_key(Key::Down, NONE);
    ui.press_key(Key::Enter, NONE);
    assert_eq!(value.get(), Some("Canada"));
    ui.press_key(Key::Enter, NONE);
    ui.type_text("b");
    ui.press_key(Key::Enter, NONE);
    assert_eq!(value.get(), Some("Canada"));
}

#[test]
fn a_missing_choice_is_kept_under_its_label() {
    let rows = countries();
    let value = signal(Some("Chile"));
    let other = signal(Some("Peru"));
    let mut ui = TestApp::builder().size(320, 480).mount(|| {
        col![
            select_of(rows).accessible_label("First").selected(value),
            select_of(rows)
                .accessible_label("Second")
                .missing_label(|key| format!("Unknown ({key})"))
                .selected(other),
            select_of(rows)
                .accessible_label("Third")
                .selected(signal(Some("Nowhere"))),
        ]
    });
    ui.select("Second").expect_value("Unknown (Peru)");
    ui.select("Third").expect_value("…");
    ui.select("First").expect_value("Chile");
    rows.update(|r| r.clear());
    ui.pump_frame();
    assert_eq!(value.get(), Some("Chile"));
    ui.select("First").expect_value("Chile");
    // The application's own change still shows.
    value.set(None);
    ui.pump_frame();
    assert_eq!(
        ui.by_role(Role::ComboBox)
            .name("First")
            .resolve()
            .node
            .value(),
        None
    );
}

#[test]
fn search_ignores_case_and_accents_and_takes_composed_text() {
    let value = signal(None);
    let mut ui = TestApp::builder().size(320, 480).mount(|| {
        select_of(countries())
            .field_label("Country")
            .search()
            .selected(value)
    });
    ui.select("Country").search("SAO TOME");
    assert_eq!(options(&mut ui), ["São Tomé"]);
    ui.press_key(Key::Enter, NONE);
    assert_eq!(value.get(), Some("São Tomé"));
    ui.expect_text("São Tomé");
    assert!(!expanded(&mut ui));

    // Typing on the closed field starts a fresh search.
    ui.type_text("ch");
    assert!(expanded(&mut ui));
    assert_eq!(options(&mut ui), ["Chile"]);
    ui.press_key(Key::Escape, NONE);
    ui.expect_text("São Tomé");

    ui.press_key(Key::Down, NONE);
    assert_eq!(options(&mut ui).len(), 5, "the last search is gone");
    ui.dispatch(sagui::core::event::Event::Ime(
        sagui::core::event::ImeEvent::Commit("bra".into()),
    ));
    ui.pump_frame();
    assert_eq!(options(&mut ui), ["Brazil"]);
    ui.press_key(Key::Home, NONE);
    ui.type_text("x");
    assert!(options(&mut ui).is_empty(), "Home moved the caret");
    ui.expect_text("No items");
    ui.press_key(Key::Enter, NONE);
    assert_eq!(value.get(), Some("São Tomé"));
}

#[test]
fn search_by_uses_your_rule() {
    let rows = signal(vec![("br", "Brazil"), ("cl", "Chile")]);
    let value = signal(None::<&'static str>);
    let mut ui = TestApp::builder().size(320, 480).mount(|| {
        select(rows, |c| c.0)
            .label(|c| c.1)
            .accessible_label("Country")
            .search_by(|c, text| c.0.starts_with(text))
            .selected(value)
    });
    ui.select("Country").search("CL").choose("Chile");
    assert_eq!(value.get(), Some("cl"));
}

#[test]
fn clearing_and_forms() {
    let value = signal(Some("Chile"));
    let changes = Rc::new(RefCell::new(Vec::new()));
    let log = changes.clone();
    let mut ui = TestApp::builder().size(320, 480).mount(|| {
        select_of(countries())
            .field_label("Country")
            .required()
            .clearable()
            .on_change(move |v| log.borrow_mut().push(v))
            .selected(value)
    });
    ui.button("Clear").click();
    assert_eq!(value.get(), None);
    assert_eq!(*changes.borrow(), [None]);
    ui.expect_text("This field is required");

    ui.select("Country").choose("Austria");
    assert_eq!(*changes.borrow(), [None, Some("Austria")]);
    ui.press_key(Key::Delete, NONE);
    assert_eq!(value.get(), None);

    // Changing the value from code is not the user's change.
    value.set(Some("Brazil"));
    ui.pump_frame();
    assert_eq!(changes.borrow().len(), 3);
}

#[test]
fn a_form_focuses_the_first_invalid_select() {
    let value = signal(None::<&'static str>);
    let mut ui = TestApp::builder().size(320, 480).mount(|| {
        form((
            select_of(countries())
                .field_label("Country")
                .required()
                .selected(value),
            submit_button("Save"),
        ))
    });
    ui.button("Save").click();
    ui.expect_text("This field is required");
    assert!(
        ui.by_role(Role::ComboBox)
            .name("Country")
            .resolve()
            .node
            .value()
            .is_none()
    );
    ui.press_key(Key::Enter, NONE);
    assert!(expanded(&mut ui), "the select has the focus");
}

#[test]
fn many_keeps_order_and_removes_by_chip_and_backspace() {
    let values = signal(Vec::<&'static str>::new());
    let changes = Rc::new(Cell::new(0));
    let count = changes.clone();
    let mut ui = TestApp::builder().size(420, 480).mount(|| {
        select_of(countries())
            .field_label("Countries")
            .selected_many(values)
            .on_change(move |_| count.set(count.get() + 1))
    });
    ui.select("Countries")
        .choose("Chile")
        .choose("Austria")
        .choose("Canada");
    assert!(expanded(&mut ui), "the dropdown stays open");
    assert_eq!(values.get(), ["Chile", "Austria", "Canada"]);
    assert_eq!(changes.get(), 3);
    ui.select("Countries")
        .expect_values(&["Chile", "Austria", "Canada"]);
    ui.by_role(Role::ListBoxOption)
        .name("Chile")
        .expect_selected();
    ui.press_key(Key::Escape, NONE);

    ui.select("Countries").remove("Austria");
    assert_eq!(values.get(), ["Chile", "Canada"]);
    ui.press_key(Key::Backspace, NONE);
    assert_eq!(values.get(), ["Chile", "Canada"], "first highlights");
    ui.press_key(Key::Backspace, NONE);
    assert_eq!(values.get(), ["Chile"]);
}

#[test]
fn a_maximum_and_select_all_over_the_filtered_items() {
    let values = signal(Vec::<&'static str>::new());
    let mut ui = TestApp::builder().size(420, 600).mount(|| {
        col![
            select_of(countries())
                .field_label("Two")
                .selected_many(signal(Vec::new()))
                .max_selected(2),
            select_of(countries())
                .field_label("All")
                .search()
                .selected_many(values)
                .select_all(),
        ]
    });
    ui.select("Two").choose("Austria").choose("Brazil");
    ui.by_role(Role::ListBoxOption)
        .name("Canada")
        .expect_disabled();
    ui.by_role(Role::ListBoxOption)
        .name("Austria")
        .expect_enabled();
    let at = ui.by_role(Role::ListBoxOption).name("Canada").bounds();
    ui.click_at(at.center());
    ui.select("Two").expect_values(&["Austria", "Brazil"]);
    ui.select("Two").close();

    ui.select("All").search("c").choose("Select all");
    assert_eq!(values.get(), ["Canada", "Chile"]);
    ui.select("All").search("").choose("Brazil");
    assert_eq!(values.get(), ["Canada", "Chile", "Brazil"]);
    ui.select("All").choose("Select all");
    assert_eq!(values.get().len(), 5);
    ui.select("All").choose("Select all");
    assert!(values.get().is_empty());
}

#[test]
fn chips_wrap_and_then_count_the_rest() {
    let values = signal(Vec::<String>::new());
    let mut ui = TestApp::builder().size(260, 480).mount(|| {
        col![
            select_of(signal(
                (0..12).map(|n| format!("Item {n}")).collect::<Vec<_>>(),
            ))
            .accessible_label("Items")
            .selected_many(values)
            .max_chip_rows(2)
        ]
    });
    let height = |ui: &mut TestApp| ui.by_role(Role::ComboBox).resolve().bounds.height();
    let empty = height(&mut ui);
    values.set(vec!["Item 0".into()]);
    ui.pump_frame();
    assert_eq!(height(&mut ui), empty);
    values.set((0..12).map(|n| format!("Item {n}")).collect());
    ui.pump_frame();
    let full = height(&mut ui);
    assert!(full > empty && full < empty * 2.5, "{empty} {full}");
    assert!(
        ui.text_runs().iter().any(|run| run.text.starts_with('+')),
        "{}",
        ui.dump()
    );
}

#[test]
fn custom_items_are_created_from_the_search_text() {
    let rows = signal(vec!["Red".to_owned()]);
    let value = signal(None::<String>);
    let mut ui = TestApp::builder().size(320, 480).mount(|| {
        select_of(rows)
            .field_label("Colour")
            .allow_custom(|text| (text.len() > 1).then(|| text.to_owned()))
            .on_change(move |v: Option<String>| {
                if let Some(v) = v
                    && !rows.get().contains(&v)
                {
                    rows.update(|r| r.push(v.clone()));
                }
            })
            .selected(value)
    });
    ui.select("Colour").search("red");
    assert_eq!(options(&mut ui), ["Red"], "it exists already");
    ui.select("Colour").search("x");
    assert!(options(&mut ui).is_empty(), "refused");
    ui.select("Colour").search("Teal");
    assert_eq!(options(&mut ui), ["Create “Teal”"]);
    ui.press_key(Key::Enter, NONE);
    assert_eq!(value.get().as_deref(), Some("Teal"));
    assert_eq!(rows.get(), ["Red", "Teal"]);
    ui.select("Colour").expect_value("Teal");
    assert!(!expanded(&mut ui));
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum City {
    Recife,
    Lima,
    Quito,
}

impl Choice for City {
    type Key = City;
    fn key(&self) -> City {
        *self
    }
    fn label(&self) -> Cow<'_, str> {
        format!("{self:?}").into()
    }
    fn disabled(&self) -> bool {
        *self == City::Quito
    }
    fn group(&self) -> Option<Cow<'_, str>> {
        Some(match self {
            City::Recife => "Brazil".into(),
            City::Lima => "Peru".into(),
            City::Quito => "Ecuador".into(),
        })
    }
    fn description(&self) -> Option<Cow<'_, str>> {
        (*self == City::Lima).then_some("Capital".into())
    }
}

#[test]
fn a_choice_describes_its_group_description_and_disabled_state() {
    let value = signal(None);
    let mut ui = TestApp::builder().size(320, 480).mount(|| {
        select_of(signal(vec![City::Recife, City::Lima, City::Quito]))
            .field_label("City")
            .selected(value)
    });
    ui.select("City").open();
    ui.by_role(Role::Group).name("Peru").expect_visible();
    ui.expect_text("Capital");
    ui.by_role(Role::ListBoxOption)
        .name("Quito")
        .expect_disabled();
    ui.select("City").choose("Lima");
    assert_eq!(value.get(), Some(City::Lima));
}

#[test]
fn options_and_the_closed_field_can_show_their_own_views() {
    let value = signal(Some("Chile"));
    let mut ui = TestApp::builder().size(320, 480).mount(|| {
        select_of(countries())
            .field_label("Country")
            .option(|row, state| {
                label(move || {
                    let mark = if state.selected() { " *" } else { "" };
                    row.with(|name| format!("Option {name}{mark}"))
                })
            })
            .value_view(|row| label(move || row.with(|name| format!("Value {name}"))))
            .selected(value)
    });
    ui.expect_text("Value Chile");
    ui.select("Country").open();
    ui.expect_text("Option Chile *");
    ui.select("Country").choose("Brazil");
    ui.expect_text("Value Brazil");
}

#[test]
fn the_highlighted_item_is_the_active_descendant() {
    let value = signal(None);
    let mut ui = single(value);
    ui.press_key(Key::Tab, NONE);
    ui.press_key(Key::Down, NONE);
    ui.press_key(Key::Down, NONE);
    let option = ui.by_role(Role::ListBoxOption).name("Brazil").resolve().id;
    let field = ui.by_role(Role::ComboBox).resolve().id;
    let update = ui.accessibility_tree();
    let node = update.nodes.iter().find(|(id, _)| *id == field).unwrap();
    assert_eq!(node.1.active_descendant(), Some(option));
    assert_eq!(update.focus, field);
    ui.assert_accessible();
}

type Requests = Rc<RefCell<VecDeque<(Query, Reply<u32>)>>>;

#[test]
fn a_remote_source_is_searched_paged_and_retried() {
    let requests: Requests = Rc::default();
    let log = requests.clone();
    let source = remote(move |query, reply| log.borrow_mut().push_back((query, reply)))
        .page_size(20)
        .min_chars(1);
    let value = signal(Some(7u32));
    let mut ui = TestApp::builder().size(320, 480).mount(|| {
        select(source, |n| *n)
            .format_label(|n| format!("Item {n}"))
            .field_label("Number")
            .search()
            .missing_label(|n| format!("Number {n}"))
            .selected(value)
    });
    let next = |requests: &Requests| requests.borrow_mut().pop_front().expect("a request");
    let busy = |ui: &mut TestApp| ui.by_role(Role::ComboBox).resolve().node.is_busy();
    ui.pump_frame();
    assert!(requests.borrow().is_empty(), "needs a character");
    ui.select("Number").expect_value("Number 7");
    ui.select("Number").open();
    ui.expect_text("Type to search");

    ui.select("Number").search("a");
    assert!(busy(&mut ui));
    let (_, stale) = next(&requests);
    ui.select("Number").search("ab");
    let (query, reply) = next(&requests);
    assert_eq!(query.text, "ab");
    reply.page((100..120).collect(), true);
    stale.page(vec![1], false);
    ui.run_tasks();
    assert!(!busy(&mut ui));
    assert_eq!(options(&mut ui)[0], "Item 100", "the stale page is ignored");

    // The next page loads near the end, without moving the rows.
    assert!(requests.borrow().is_empty());
    for _ in 0..18 {
        ui.press_key(Key::Down, NONE);
    }
    ui.pump_frame();
    let top = ui.by_role(Role::ListBoxOption).name("Item 118").bounds();
    let (query, reply) = next(&requests);
    assert_eq!(query.offset, 20);
    reply.page((119..130).collect(), false);
    ui.run_tasks();
    assert_eq!(
        ui.by_role(Role::ListBoxOption).name("Item 118").bounds(),
        top
    );
    // The second page repeats a key: it is one row, not two.
    let row = ui.by_role(Role::ListBoxOption).name("Item 118").resolve();
    assert_eq!(row.node.size_of_set(), Some(30));
    ui.press_key(Key::End, NONE);
    ui.press_key(Key::Escape, NONE);

    // Dropping a reply is a failure that can be retried.
    ui.select("Number").search("c");
    drop(next(&requests));
    ui.run_tasks();
    ui.expect_text("Could not load");
    ui.button("Retry").click();
    let (_, reply) = next(&requests);
    reply.page(vec![7, 8], false);
    ui.run_tasks();
    ui.select("Number").expect_value("Item 7");
    ui.select("Number").choose("Item 8");
    assert_eq!(value.get(), Some(8));

    // The label of a chosen item is remembered when its page is gone.
    ui.select("Number").search("d");
    next(&requests).1.page(vec![], false);
    ui.run_tasks();
    ui.expect_text("No items");
    ui.press_key(Key::Escape, NONE);
    ui.select("Number").expect_value("Item 8");
}

#[test]
fn a_hundred_thousand_items_build_only_what_is_shown() {
    let rows = signal(
        (0..100_000)
            .map(|n| format!("Item {n}"))
            .collect::<Vec<_>>(),
    );
    let value = signal(None::<String>);
    let mut ui = TestApp::builder().size(320, 480).mount(|| {
        select_of(rows)
            .accessible_label("Items")
            .search()
            .selected(value)
    });
    let start = std::time::Instant::now();
    ui.select("Items").open();
    let open = start.elapsed();
    assert!((8..=10).contains(&options(&mut ui).len()));
    let start = std::time::Instant::now();
    for c in ["9", "9", "9", "9"] {
        ui.type_text(c);
    }
    let typed = start.elapsed() / 4;
    println!("open {open:?}, per keystroke {typed:?}");
    assert_eq!(options(&mut ui)[0], "Item 9999");
}

#[test]
fn a_form_sees_the_select_as_dirty_and_resets_it() {
    let state = FormState::new();
    let one = signal(Some("Chile"));
    let many = signal(vec!["Austria"]);
    let joined = state.clone();
    let mut ui = TestApp::builder().size(320, 480).mount(|| {
        form((
            select_of(countries()).field_label("Country").selected(one),
            select_of(countries())
                .field_label("Countries")
                .selected_many(many),
            reset_button("Reset"),
        ))
        .state(joined)
    });
    assert!(!state.dirty());
    ui.select("Country").choose("Brazil");
    ui.select("Countries").choose("Brazil").close();
    assert!(state.dirty());
    assert_eq!(many.get(), ["Austria", "Brazil"]);

    ui.button("Reset").click();
    assert_eq!(one.get(), Some("Chile"));
    assert_eq!(many.get(), ["Austria"]);
    assert!(!state.dirty());
    ui.select("Country").expect_value("Chile");
    ui.select("Countries").expect_values(&["Austria"]);
}

#[test]
fn the_dropdown_takes_your_loading_and_empty_views() {
    type Replies = Rc<RefCell<Vec<Reply<u32>>>>;
    let replies: Replies = Rc::default();
    let log = replies.clone();
    let mut ui = TestApp::builder().size(320, 480).mount(|| {
        let source = remote(move |_, reply| log.borrow_mut().push(reply));
        select_of(source)
            .field_label("Number")
            .loading(|| label("Fetching"))
            .empty(|| label("Nothing here"))
            .selected(signal(None))
    });
    ui.select("Number").open();
    ui.expect_text("Fetching");
    replies
        .borrow_mut()
        .pop()
        .expect("a request")
        .page(vec![], false);
    ui.run_tasks();
    ui.expect_text("Nothing here");
}

#[test]
fn a_failed_view_of_your_own_can_retry_without_closing_the_dropdown() {
    type Replies = Rc<RefCell<Vec<Reply<u32>>>>;
    let replies: Replies = Rc::default();
    let log = replies.clone();
    let mut ui = TestApp::builder().size(320, 480).mount(|| {
        let source = remote(move |_, reply| log.borrow_mut().push(reply));
        select_of(source)
            .field_label("Number")
            .failed(|message, retry| button(format!("{message}: again")).on_click(move || retry()))
            .selected(signal(None))
    });
    ui.select("Number").open();
    let next = || replies.borrow_mut().pop().expect("a request");
    next().fail("Broke");
    ui.run_tasks();
    ui.button("Broke: again").click();
    assert!(expanded(&mut ui));
    next().page(vec![4], false);
    ui.run_tasks();
    assert_eq!(options(&mut ui), ["4"]);
}

/// The option Enter would take.
fn highlighted(ui: &mut TestApp) -> String {
    let field = ui.by_role(Role::ComboBox).resolve().id;
    let tree = ui.accessibility_tree();
    let active = tree
        .nodes
        .iter()
        .find(|(id, _)| *id == field)
        .and_then(|(_, node)| node.active_descendant())
        .expect("an active descendant");
    ui.semantics()
        .into_iter()
        .find(|node| node.id == active)
        .expect("shown")
        .name()
        .to_owned()
}

fn numbers() -> RwSignal<Vec<String>> {
    signal((0..200).map(|n| format!("Item {n}")).collect())
}

#[test]
fn it_opens_at_the_chosen_item_and_a_search_at_the_first_match() {
    let value = signal(Some("Item 150".to_owned()));
    let mut ui = TestApp::builder().size(320, 480).mount(|| {
        col![
            select_of(numbers())
                .field_label("One")
                .search()
                .selected(value)
        ]
    });
    ui.press_key(Key::Tab, NONE);
    ui.press_key(Key::Down, NONE);
    assert_eq!(highlighted(&mut ui), "Item 150");
    ui.by_role(Role::ListBoxOption)
        .name("Item 150")
        .expect_visible();
    ui.press_key(Key::Escape, NONE);

    // Typing on the closed field searches: the first match, not the choice.
    ui.type_text("Item 15");
    assert_eq!(highlighted(&mut ui), "Item 15");
}

#[test]
fn several_open_at_the_first_chosen() {
    let values = signal(vec!["Item 120".to_owned(), "Item 4".to_owned()]);
    let mut ui = TestApp::builder().size(320, 480).mount(|| {
        col![
            select_of(numbers())
                .field_label("Many")
                .selected_many(values)
                .select_all()
        ]
    });
    ui.press_key(Key::Tab, NONE);
    ui.press_key(Key::Down, NONE);
    assert_eq!(highlighted(&mut ui), "Item 120");
    ui.by_role(Role::ListBoxOption)
        .name("Item 120")
        .expect_visible();
}

#[test]
fn pasted_text_searches() {
    let value = signal(None);
    let mut ui = TestApp::builder().size(320, 480).mount(|| {
        col![
            select_of(countries())
                .field_label("Country")
                .search()
                .selected(value)
        ]
    });
    ui.set_clipboard_text("BRAZ");
    ui.press_key(Key::Tab, NONE);
    // Into the closed field it opens the list, like typing.
    ui.press_key(Key::Char('v'), Modifiers::CTRL);
    assert!(expanded(&mut ui));
    assert_eq!(options(&mut ui), ["Brazil"]);
    ui.set_clipboard_text("tome");
    ui.press_key(Key::Char('a'), Modifiers::CTRL);
    ui.press_key(Key::Char('v'), Modifiers::CTRL);
    assert_eq!(options(&mut ui), ["São Tomé"]);
}

#[test]
fn a_longer_search_only_looks_at_what_the_shorter_one_found() {
    let rows = signal((0..1000).map(|n| format!("Item {n}")).collect::<Vec<_>>());
    let calls = Rc::new(Cell::new(0));
    let count = calls.clone();
    let mut ui = TestApp::builder().size(320, 480).mount(|| {
        col![
            select(rows, |name| name.clone())
                .format_label(move |name| {
                    count.set(count.get() + 1);
                    name.clone()
                })
                .field_label("Items")
                .search()
                .selected(signal(None))
        ]
    });
    ui.select("Items").search("9");
    calls.set(0);
    ui.type_text("9");
    assert!(calls.get() < 600, "{} labels read", calls.get());
    assert_eq!(options(&mut ui)[0], "Item 99");

    // A change of the items, and a shorter text, look at everything again.
    rows.update(|r| r.insert(0, "Item 99 new".into()));
    ui.pump_frame();
    assert_eq!(options(&mut ui)[0], "Item 99 new");
    ui.press_key(Key::Backspace, NONE);
    ui.press_key(Key::Backspace, NONE);
    ui.type_text("5");
    assert_eq!(options(&mut ui)[0], "Item 5");
}

#[test]
fn a_remote_select_asks_nothing_until_it_is_opened() {
    let requests: Requests = Rc::default();
    let log = requests.clone();
    let value = signal(Some(7u32));
    let mut ui = TestApp::builder().size(320, 480).mount(|| {
        let source = remote(move |query, reply| log.borrow_mut().push_back((query, reply)));
        select(source, |n| *n)
            .format_label(|n| format!("Item {n}"))
            .field_label("Number")
            .search()
            .missing_label(|n| format!("Number {n}"))
            .selected(value)
    });
    let wait = |ui: &mut TestApp| ui.advance_time(std::time::Duration::from_secs(1));
    wait(&mut ui);
    ui.press_key(Key::Tab, NONE);
    wait(&mut ui);
    ui.select("Number").expect_value("Number 7");
    assert_eq!(requests.borrow().len(), 0, "mount and focus ask nothing");

    ui.press_key(Key::Down, NONE);
    assert_eq!(requests.borrow().len(), 1, "opening asks at once");
    let (query, reply) = requests.borrow_mut().pop_front().unwrap();
    assert_eq!(query.text, "");
    reply.page(vec![7, 8], false);
    ui.run_tasks();
    ui.press_key(Key::Escape, NONE);
    ui.press_key(Key::Down, NONE);
    wait(&mut ui);
    assert_eq!(
        requests.borrow().len(),
        0,
        "reopening shows what was loaded"
    );
    assert_eq!(options(&mut ui), ["Item 7", "Item 8"]);

    // Closing after a search asks nothing; the next open wants every item again.
    ui.type_text("8");
    wait(&mut ui);
    requests
        .borrow_mut()
        .pop_front()
        .unwrap()
        .1
        .page(vec![8], false);
    ui.run_tasks();
    ui.press_key(Key::Escape, NONE);
    wait(&mut ui);
    assert_eq!(requests.borrow().len(), 0, "closing asks nothing");
    ui.press_key(Key::Down, NONE);
    assert_eq!(requests.borrow().len(), 1);
    assert_eq!(requests.borrow()[0].0.text, "");
}

#[test]
fn typing_on_a_closed_select_sends_one_search() {
    let requests: Requests = Rc::default();
    let log = requests.clone();
    let mut ui = TestApp::builder().size(320, 480).mount(|| {
        let source = remote(move |query, reply| log.borrow_mut().push_back((query, reply)));
        select(source, |n| *n)
            .format_label(|n| format!("Item {n}"))
            .field_label("Number")
            .search()
            .selected(signal(None))
    });
    ui.press_key(Key::Tab, NONE);
    ui.type_text("4");
    ui.type_text("2");
    assert!(ui.by_role(Role::ComboBox).resolve().node.is_busy());
    ui.advance_time(std::time::Duration::from_secs(1));
    let texts: Vec<String> = requests.borrow().iter().map(|r| r.0.text.clone()).collect();
    assert_eq!(texts, ["42"]);
}

#[test]
fn a_preloading_source_is_asked_at_mount() {
    let requests: Requests = Rc::default();
    let log = requests.clone();
    let value = signal(Some(7u32));
    let mut ui = TestApp::builder().size(320, 480).mount(|| {
        let source =
            remote(move |query, reply| log.borrow_mut().push_back((query, reply))).preload();
        select(source, |n| *n)
            .format_label(|n| format!("Item {n}"))
            .field_label("Number")
            .selected(value)
    });
    let (_, reply) = requests.borrow_mut().pop_front().expect("a request");
    reply.page(vec![7, 8], false);
    ui.run_tasks();
    ui.select("Number").expect_value("Item 7");
    ui.select("Number").open();
    assert!(requests.borrow().is_empty());
}
