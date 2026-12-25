//! The command palette.
#![cfg(feature = "headless")]

use sagui::core::accesskit::Role;
use sagui::core::color::Brush;
use sagui::core::command::KeyChord;
use sagui::core::render::RenderCommand;
use sagui::headless::TestApp;
use sagui::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

type Log = Rc<RefCell<Vec<&'static str>>>;

const CTRL_K: KeyChord = KeyChord::ctrl(Key::Char('k'));

fn command(log: &Log, name: &'static str) -> UiAction {
    let log = log.clone();
    action(name).run(move || log.borrow_mut().push(name))
}

fn app(log: &Log) -> TestApp {
    let log = log.clone();
    TestApp::builder().size(800, 600).mount(move || {
        let save = command(&log, "Save").shortcut(KeyChord::ctrl(Key::Char('s')));
        let delete = command(&log, "Delete").enabled(false);
        vstack((
            button("Before"),
            command_palette()
                .group("Arquivo", [command(&log, "Abrir relatório"), delete, save])
                .actions([command(&log, "Settings")])
                .shortcut(CTRL_K),
        ))
    })
}

fn open(ui: &mut TestApp) {
    ui.press_key(Key::Char('k'), Modifiers::CTRL);
}

/// The names of the listed commands, top to bottom.
fn listed(ui: &mut TestApp) -> Vec<String> {
    ui.dump()
        .lines()
        .filter_map(|line| line.trim().strip_prefix("ListBoxOption \""))
        .map(|rest| rest.split('"').next().unwrap_or_default().to_owned())
        .collect()
}

fn is_open(ui: &mut TestApp) -> bool {
    ui.dump().contains("Dialog \"Command palette\"")
}

#[test]
fn the_shortcut_opens_it_and_escape_returns_the_focus() {
    let log = Log::default();
    let mut ui = app(&log);
    ui.press_key(Key::Tab, Modifiers::empty());
    let before = ui.focused();
    assert!(!is_open(&mut ui));
    open(&mut ui);
    assert!(is_open(&mut ui));
    assert_eq!(
        listed(&mut ui),
        ["Abrir relatório", "Delete", "Save", "Settings"]
    );
    ui.press_key(Key::Escape, Modifiers::empty());
    assert!(!is_open(&mut ui));
    assert_eq!(ui.focused(), before);
    open(&mut ui);
    assert!(is_open(&mut ui), "opens again");
}

#[test]
fn nothing_is_bound_unless_the_application_says_so() {
    let mut ui = TestApp::builder()
        .size(400, 400)
        .mount(|| command_palette().actions([action("Save")]));
    open(&mut ui);
    assert!(!is_open(&mut ui));
}

#[test]
fn typing_searches_labels_and_groups_without_case_or_accents() {
    let log = Log::default();
    let mut ui = app(&log);
    open(&mut ui);
    ui.type_text("RELATORIO");
    assert_eq!(listed(&mut ui), ["Abrir relatório"]);
    ui.press_key(Key::Char('a'), Modifiers::CTRL);
    ui.type_text("arqui");
    assert_eq!(listed(&mut ui), ["Abrir relatório", "Delete", "Save"]);
    ui.press_key(Key::Char('a'), Modifiers::CTRL);
    ui.type_text("zzz");
    assert!(listed(&mut ui).is_empty());
    ui.press_key(Key::Enter, Modifiers::empty());
    assert!(is_open(&mut ui));
    assert!(log.borrow().is_empty());
}

#[test]
fn enter_runs_the_highlighted_command_and_recent_ones_come_first() {
    let log = Log::default();
    let mut ui = app(&log);
    ui.press_key(Key::Tab, Modifiers::empty());
    let before = ui.focused();
    open(&mut ui);
    // Down steps over the disabled command.
    ui.press_key(Key::Down, Modifiers::empty());
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(*log.borrow(), ["Save"]);
    assert!(!is_open(&mut ui));
    assert_eq!(ui.focused(), before);
    open(&mut ui);
    assert_eq!(listed(&mut ui)[..2], ["Save", "Abrir relatório"]);
    ui.type_text("sett");
    ui.press_key(Key::Enter, Modifiers::empty());
    open(&mut ui);
    assert_eq!(listed(&mut ui)[..2], ["Settings", "Save"]);
}

#[test]
fn a_click_runs_a_command_except_a_disabled_one() {
    let log = Log::default();
    let mut ui = app(&log);
    open(&mut ui);
    let delete = ui.by_role(Role::ListBoxOption).name("Delete").bounds();
    ui.click_at(delete.center());
    assert!(is_open(&mut ui));
    ui.by_role(Role::ListBoxOption).name("Settings").click();
    assert!(!is_open(&mut ui));
    assert_eq!(*log.borrow(), ["Settings"]);
}

#[test]
fn a_press_beside_it_closes_it_and_a_signal_opens_it() {
    let shown = signal(false);
    let mut ui = TestApp::builder()
        .size(800, 600)
        .mount(move || command_palette().actions([action("Save")]).open(shown));
    shown.set(true);
    ui.run_until_idle();
    assert!(is_open(&mut ui));
    ui.click_at(sagui::core::geometry::Point::new(10.0, 590.0));
    assert!(!is_open(&mut ui));
    assert!(!shown.get_untracked());
}

#[test]
fn many_commands_scroll_with_the_highlight() {
    let log = Log::default();
    let inner = log.clone();
    let mut ui = TestApp::builder().size(600, 500).mount(move || {
        let actions = (0..30).map(|i| command(&inner, Box::leak(format!("C{i}").into_boxed_str())));
        command_palette().actions(actions).shortcut(CTRL_K)
    });
    open(&mut ui);
    for _ in 0..20 {
        ui.press_key(Key::Down, Modifiers::empty());
    }
    assert!(listed(&mut ui).contains(&"C20".to_owned()));
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(*log.borrow(), ["C20"]);
}

#[test]
fn the_panel_is_as_tall_as_what_it_lists() {
    let log = Log::default();
    let mut ui = app(&log);
    open(&mut ui);
    let height = |ui: &mut TestApp| ui.by_role(Role::ListBox).bounds().height();
    let all = height(&mut ui);
    ui.type_text("sett");
    assert!(height(&mut ui) < all * 0.5);
    ui.press_key(Key::Char('a'), Modifiers::CTRL);
    ui.press_key(Key::Backspace, Modifiers::empty());
    assert_eq!(height(&mut ui), all);
}

#[cfg(feature = "pixels")]
#[test]
fn the_painted_panel_shrinks_with_the_list() {
    let mut ui = TestApp::builder().size(640, 460).pixels().mount(|| {
        let actions = ["Open", "Save", "Close", "Print", "Quit"].map(action);
        command_palette().actions(actions).shortcut(CTRL_K)
    });
    open(&mut ui);
    let below = ui.by_role(Role::ListBox).bounds().y1 as u32 - 10;
    let ink = |ui: &TestApp| ui.pixmap().pixel(320, below).map(|p| p.demultiply());
    let panel = ink(&ui);
    ui.type_text("Sav");
    assert_ne!(ink(&ui), panel, "the old panel is still painted");
}

#[test]
fn a_pointer_that_rests_does_not_take_the_highlight() {
    let log = Log::default();
    // Where the third row will be.
    let third = {
        let mut ui = app(&log);
        open(&mut ui);
        ui.by_role(Role::ListBoxOption)
            .name("Save")
            .bounds()
            .center()
    };
    let mut ui = app(&log);
    ui.move_to(third);
    open(&mut ui);
    ui.type_text("arqui");
    // A host may report the pointer again where it is.
    ui.move_to(third);
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(*log.borrow(), ["Abrir relatório"]);

    open(&mut ui);
    ui.move_to(third + sagui::core::geometry::Vec2::new(3.0, 0.0));
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(*log.borrow(), ["Abrir relatório", "Save"]);
}

#[test]
fn a_resting_pointer_does_not_move_the_highlight_of_a_select() {
    let chosen = signal(None);
    let mut ui = TestApp::builder().size(400, 400).mount(move || {
        vstack((select(signal(vec!["One", "Two", "Three"]), |s| *s)
            .label(|s| *s)
            .selected(chosen),))
    });
    ui.press_key(Key::Tab, Modifiers::empty());
    ui.press_key(Key::Enter, Modifiers::empty());
    let third = ui
        .by_role(Role::ListBoxOption)
        .name("Three")
        .bounds()
        .center();
    ui.press_key(Key::Escape, Modifiers::empty());
    ui.move_to(third);
    ui.press_key(Key::Enter, Modifiers::empty());
    ui.move_to(third);
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(chosen.get_untracked(), Some("One"));
}

#[test]
fn a_command_is_found_by_its_keywords() {
    let mut ui = TestApp::builder().size(600, 400).mount(|| {
        let quit = action("Quit").keywords("exit close leave");
        command_palette()
            .actions([action("Exit preview"), quit, action("Save")])
            .shortcut(CTRL_K)
    });
    open(&mut ui);
    ui.type_text("EXIT");
    // What the label says comes first.
    assert_eq!(listed(&mut ui), ["Exit preview", "Quit"]);
}

#[test]
fn the_highlighted_row_lines_up_with_the_search_box_and_clears_the_scrollbar() {
    for count in [3, 30] {
        let open = signal(true);
        let ui = TestApp::builder().size(800, 600).mount(move || {
            let commands: Vec<_> = (0..count)
                .map(|i| action(format!("Page {i}")).run(|| {}))
                .collect();
            command_palette().actions(commands).open(open)
        });
        let fill = Theme::default().colors.hover;
        let row = ui
            .commands()
            .iter()
            .find_map(|c| match c {
                RenderCommand::FillRoundedRect {
                    rect,
                    brush: Brush::Solid(color),
                } if *color == fill => Some(rect.rect()),
                _ => None,
            })
            .expect("a highlighted row");
        let semantics = ui.semantics();
        let field = semantics
            .iter()
            .find(|n| n.node.role() == Role::SearchInput)
            .unwrap()
            .bounds;
        assert_eq!(row.x0, field.x0, "{count} commands");
        if count == 3 {
            assert_eq!(row.x1, field.x1);
        } else {
            // The thumb ends at the box's edge and is 8 wide under the pointer.
            assert!(row.x1 <= field.x1 - 8.0, "{row:?} {field:?}");
        }
    }
}

/// The names of the listed entries, after typing `text`.
fn search(ui: &mut TestApp, text: &str) -> Vec<String> {
    ui.press_key(Key::Char('a'), Modifiers::CTRL);
    ui.press_key(Key::Backspace, Modifiers::empty());
    ui.type_text(text);
    listed(ui)
}

fn enter(ui: &mut TestApp) {
    ui.press_key(Key::Enter, Modifiers::empty());
}

fn down(ui: &mut TestApp) {
    ui.press_key(Key::Down, Modifiers::empty());
}

/// The highlighted entry: what Enter would take.
fn highlighted(ui: &mut TestApp) -> String {
    ui.semantics()
        .iter()
        .filter(|n| n.node.role() == Role::ListBoxOption && n.current)
        .filter_map(|n| n.node.label().map(str::to_owned))
        .collect()
}

/// What the live region of the dialog says.
fn said(ui: &mut TestApp) -> String {
    ui.semantics()
        .iter()
        .filter(|n| n.key.as_deref() == Some("results"))
        .filter_map(|n| n.node.label().map(str::to_owned))
        .collect()
}

#[test]
fn the_best_matches_come_first_across_groups() {
    let mut ui = TestApp::builder().size(600, 600).mount(|| {
        command_palette()
            .group(
                "One",
                [
                    palette_item(action("Alpha")).description("the log"),
                    action("Catalog").into(),
                    action("Old log").into(),
                ],
            )
            .group("Two", [action("Logs"), action("Log"), action("Dialog")])
            .group("Logging", [action("Beta")])
            .shortcut(CTRL_K)
    });
    open(&mut ui);
    assert_eq!(
        search(&mut ui, "LOG"),
        [
            "Log", "Logs", "Old log", "Catalog", "Dialog", "Alpha", "Beta"
        ]
    );
    assert_eq!(highlighted(&mut ui), "Log");
    assert_eq!(said(&mut ui), "Results: 7");
    // Several words in any order, also shared with the second line.
    assert_eq!(search(&mut ui, "log old"), ["Old log"]);
    assert_eq!(search(&mut ui, "log alpha"), ["Alpha"]);
}

#[test]
fn results_come_from_the_data_and_follow_it() {
    let names = signal(vec!["orders", "payments"]);
    let log = Log::default();
    let inner = log.clone();
    let mut ui = TestApp::builder().size(600, 600).mount(move || {
        let log = inner.clone();
        command_palette()
            .actions([action("Settings")])
            .results("Streams", move |text| {
                names
                    .get()
                    .into_iter()
                    .filter(|name| search::matches_words(name, text))
                    .map(|name| {
                        palette_item(command(&log, name))
                            .description("Stream")
                            .trailing("2.1M messages")
                    })
                    .collect::<Vec<_>>()
            })
            .shortcut(CTRL_K)
    });
    open(&mut ui);
    assert_eq!(listed(&mut ui), ["Settings", "orders", "payments"]);
    down(&mut ui);
    down(&mut ui);
    assert_eq!(highlighted(&mut ui), "payments");
    // The data changes while it is open: the highlight stays on its result.
    names.set(vec!["audit", "orders", "payments"]);
    ui.run_until_idle();
    assert_eq!(listed(&mut ui), ["Settings", "audit", "orders", "payments"]);
    assert_eq!(highlighted(&mut ui), "payments");
    assert_eq!(said(&mut ui), "Results: 4");
    let row = ui
        .semantics()
        .into_iter()
        .find(|n| n.node.label() == Some("audit"))
        .unwrap();
    assert_eq!(row.node.description(), Some("Stream, 2.1M messages"));
    enter(&mut ui);
    assert_eq!(*log.borrow(), ["payments"]);
    open(&mut ui);
    assert_eq!(search(&mut ui, "ord"), ["orders"]);
    enter(&mut ui);
    assert_eq!(*log.borrow(), ["payments", "orders"]);
}

#[test]
fn a_group_lists_its_limit_and_shows_the_rest_on_demand() {
    let log = Log::default();
    let inner = log.clone();
    let mut ui = TestApp::builder().size(600, 600).mount(move || {
        let group = ["a1", "a2", "a3", "a4"].map(|name| command(&inner, name));
        command_palette()
            .group("Letters", group)
            .actions([action("b1"), action("b2"), action("b3")])
            .group_limit(2)
            .shortcut(CTRL_K)
    });
    open(&mut ui);
    let more = "Show more in Letters";
    assert_eq!(listed(&mut ui), ["a1", "a2", more, "b1", "b2", "b3"]);
    assert_eq!(said(&mut ui), "Results: 5");
    down(&mut ui);
    down(&mut ui);
    assert_eq!(highlighted(&mut ui), more);
    enter(&mut ui);
    assert!(is_open(&mut ui));
    assert_eq!(listed(&mut ui), ["a1", "a2", "a3", "a4", "b1", "b2", "b3"]);
    assert_eq!(highlighted(&mut ui), "a3");
    enter(&mut ui);
    assert_eq!(*log.borrow(), ["a3"]);
    // A click shows the rest too, and leaves it open.
    open(&mut ui);
    ui.by_role(Role::ListBoxOption).name(more).click();
    assert!(is_open(&mut ui));
    assert!(listed(&mut ui).contains(&"a4".to_owned()));
}

type Asked = Rc<RefCell<Vec<(Query, Reply<&'static str>)>>>;

fn searching(log: &Log, asked: &Asked) -> TestApp {
    let (log, asked) = (log.clone(), asked.clone());
    TestApp::builder().size(600, 600).mount(move || {
        let (log, asked) = (log.clone(), asked.clone());
        let source = remote(move |query, reply| asked.borrow_mut().push((query, reply)));
        command_palette()
            .actions([command(&log, "Open order list")])
            .remote_results("Orders", source, move |name: &&'static str| {
                command(&log, name)
            })
            .shortcut(CTRL_K)
    })
}

fn answer(ui: &mut TestApp, asked: &Asked, items: &[&'static str]) {
    let (_, reply) = asked.borrow_mut().pop().expect("a request");
    reply.page(items.to_vec(), false);
    ui.run_until_idle();
}

fn pause(ui: &mut TestApp) {
    ui.advance_time(std::time::Duration::from_millis(300));
}

#[test]
fn slow_results_say_they_are_loading_and_enter_takes_nothing_unseen() {
    let (log, asked) = (Log::default(), Asked::default());
    let mut ui = searching(&log, &asked);
    open(&mut ui);
    assert_eq!(said(&mut ui), "Loading…");
    answer(&mut ui, &asked, &["order 1", "order 2"]);
    assert_eq!(said(&mut ui), "Results: 3");
    assert_eq!(listed(&mut ui), ["Open order list", "order 1", "order 2"]);

    // The old results stay, but are not for this text.
    ui.type_text("order");
    assert_eq!(said(&mut ui), "Loading…");
    assert_eq!(highlighted(&mut ui), "order 1");
    enter(&mut ui);
    assert!(is_open(&mut ui));
    assert!(log.borrow().is_empty());

    // The user has not moved: the best match takes the highlight.
    pause(&mut ui);
    assert_eq!(asked.borrow().last().unwrap().0.text, "order");
    answer(&mut ui, &asked, &["order 9", "order"]);
    assert_eq!(highlighted(&mut ui), "order");
    enter(&mut ui);
    assert_eq!(*log.borrow(), ["order"]);
}

#[test]
fn the_highlight_stays_where_the_user_put_it_when_results_arrive() {
    let (log, asked) = (Log::default(), Asked::default());
    let mut ui = searching(&log, &asked);
    open(&mut ui);
    answer(&mut ui, &asked, &[]);
    ui.type_text("order");
    pause(&mut ui);
    assert_eq!(listed(&mut ui), ["Open order list"]);
    // A command of the application can run while the search is on its way.
    assert_eq!(highlighted(&mut ui), "Open order list");
    answer(&mut ui, &asked, &["order 1", "order 2"]);
    assert_eq!(highlighted(&mut ui), "order 1");
    down(&mut ui);
    assert_eq!(highlighted(&mut ui), "order 2");
    // The same text asked again, with a better match before it.
    ui.type_text("x");
    ui.press_key(Key::Backspace, Modifiers::empty());
    ui.run_until_idle();
    assert_eq!(highlighted(&mut ui), "order 1");
}

#[test]
fn a_search_that_fails_can_be_tried_again() {
    let (log, asked) = (Log::default(), Asked::default());
    let mut ui = searching(&log, &asked);
    open(&mut ui);
    let (_, reply) = asked.borrow_mut().pop().unwrap();
    reply.fail("No connection");
    ui.run_until_idle();
    assert_eq!(said(&mut ui), "No connection");
    ui.by_role(Role::Button).name("Retry").click();
    answer(&mut ui, &asked, &["order 1"]);
    assert_eq!(listed(&mut ui), ["Open order list", "order 1"]);
    assert_eq!(said(&mut ui), "Results: 2");
    // The search box still has the keyboard.
    ui.type_text("zz");
    assert!(listed(&mut ui).iter().all(|name| name == "order 1"));
}
