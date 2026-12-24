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
