//! `dialog`: the modal layer, its keys, focus and semantics.

use super::*;
use sagui_core::accesskit::Role;
use sagui_core::reactive::{RwSignal, signal};
use sagui_widgets::{
    MenuItem, MessageButton, MessageButtonRole, PromptIconKind, SimpleDate, button, context_menu,
    date_picker, dialog, dyn_view, message_box_view, select, show, text_box, vstack,
};

fn key(ui: &mut TestHarness, key: Key) {
    ui.press_key(key, Modifiers::empty());
}
fn count(ui: &mut TestHarness, name: &str) -> usize {
    ui.semantics().iter().filter(|n| n.name() == name).count()
}
fn focused(ui: &mut TestHarness, name: &str) -> bool {
    let id = ui.by_role(Role::Button).name(name).resolve().owner;
    ui.focused() == Some(id)
}

struct Form {
    ui: TestHarness,
    open: RwSignal<bool>,
    dirty: RwSignal<bool>,
    saved: RwSignal<usize>,
    cancelled: RwSignal<usize>,
    behind: RwSignal<usize>,
}

fn form() -> Form {
    let open = signal(false);
    let dirty = signal(false);
    let (saved, cancelled, behind) = (signal(0), signal(0), signal(0));
    let name = signal(String::new());
    let ui = TestHarness::new(vstack((
        button("edit").on_click(move || open.set(true)),
        button("behind").on_click(move || behind.update(|n| *n += 1)),
        dialog(open, move || {
            vstack((
                text_box(name).test_id("name"),
                button("save").on_click(move || {
                    saved.update(|n| *n += 1);
                    open.set(false);
                }),
            ))
        })
        .title("Edit name")
        .on_close_request(move || !dirty.get())
        .default_action(move |_| saved.update(|n| *n += 10))
        .cancel(move |_| cancelled.update(|n| *n += 1)),
    )))
    .with_size(500., 400.);
    Form {
        ui,
        open,
        dirty,
        saved,
        cancelled,
        behind,
    }
}

fn edit(ui: &mut TestHarness) {
    ui.by_role(Role::Button).name("edit").click();
}

#[test]
fn a_dialog_is_a_titled_modal_and_hides_what_is_behind() {
    let mut f = form();
    let behind = f.ui.by_role(Role::Button).name("behind").bounds();
    edit(&mut f.ui);
    let node = f.ui.by_role(Role::Dialog).name("Edit name").resolve();
    assert!(node.node.is_modal());
    assert!(node.bounds.width() <= 360.5 && node.bounds.x0 > 50.);
    assert_eq!(count(&mut f.ui, "behind"), 0);
    f.ui.click_at(behind.center());
    assert_eq!(f.behind.get(), 0);
    assert!(f.open.get(), "a press on the backdrop does not close");
}

#[test]
fn dialog_traps_focus_and_restores_it() {
    let mut f = form();
    key(&mut f.ui, Key::Tab);
    key(&mut f.ui, Key::Enter);
    assert!(f.open.get());
    let field = f.ui.by_test_id("name").resolve().owner;
    assert_eq!(f.ui.focused(), Some(field));
    for name in ["save", "", "save"] {
        key(&mut f.ui, Key::Tab);
        if name.is_empty() {
            assert_eq!(f.ui.focused(), Some(field));
        } else {
            assert!(focused(&mut f.ui, name));
        }
    }
    key(&mut f.ui, Key::Escape);
    assert!(focused(&mut f.ui, "edit"));
}

#[test]
fn escape_asks_the_guard_then_cancels() {
    let mut f = form();
    edit(&mut f.ui);
    f.dirty.set(true);
    key(&mut f.ui, Key::Escape);
    assert!(f.open.get() && f.cancelled.get() == 0);
    f.dirty.set(false);
    key(&mut f.ui, Key::Escape);
    assert!(!f.open.get());
    assert_eq!(f.cancelled.get(), 1);
    edit(&mut f.ui);
    assert!(f.ui.has_open_popups(), "it opens again");
}

#[test]
fn enter_runs_the_default_action_unless_a_button_has_focus() {
    let mut f = form();
    edit(&mut f.ui);
    key(&mut f.ui, Key::Enter);
    assert_eq!(f.saved.get(), 10);
    key(&mut f.ui, Key::Tab);
    key(&mut f.ui, Key::Enter);
    assert_eq!(f.saved.get(), 11);
    assert!(!f.open.get() && !f.ui.has_open_popups());
}

#[test]
fn pickers_inside_a_dialog_keep_it_open() {
    let open = signal(true);
    let rows = signal(vec!["Row 0", "Row 1", "Row 2"]);
    let chosen = signal(None);
    let date = signal(SimpleDate::new(2026, 3, 10));
    let mut ui = TestHarness::new(vstack((dialog(open, move || {
        vstack((
            select(rows, |r| *r)
                .label(|r| *r)
                .selected(chosen)
                .test_id("select"),
            date_picker(date).test_id("date"),
        ))
    }),)))
    .with_size(500., 500.);
    ui.pump_frame();
    ui.by_test_id("select").click();
    ui.by_role(Role::ListBoxOption).name("Row 1").click();
    assert_eq!(chosen.get(), Some("Row 1"));
    assert!(open.get());
    ui.by_role(Role::Button).name("Open calendar").click();
    assert!(ui.has_open_popups());
    key(&mut ui, Key::Escape);
    assert!(
        open.get() && ui.has_open_popups(),
        "only the calendar closed"
    );
    key(&mut ui, Key::Escape);
    assert!(!open.get() && !ui.has_open_popups());
}

#[test]
fn a_menu_item_can_open_a_dialog() {
    let open = signal(false);
    let mut ui = TestHarness::new(vstack((
        context_menu(
            button("area").frame_height(100.),
            vec![MenuItem::action("rename", move |_| open.set(true))],
        ),
        dialog(open, || button("ok")),
    )))
    .with_size(400., 300.);
    ui.right_click_at(Point::new(10., 10.));
    ui.by_role(Role::MenuItem).name("rename").click();
    assert!(open.get());
    ui.by_role(Role::Button).name("ok").expect_visible();
}

#[test]
fn message_box_names_the_dialog_that_holds_it() {
    let open = signal(true);
    let mut ui = TestHarness::new(vstack((dialog(open, move || {
        message_box_view(
            "Delete file?",
            "This cannot be undone.",
            PromptIconKind::Warning,
            None::<(String, RwSignal<bool>)>,
            vec![MessageButton::new(
                "Delete",
                MessageButtonRole::Destructive,
                move |_| open.set(false),
            )],
        )
    }),)))
    .with_size(500., 400.);
    ui.pump_frame();
    ui.by_role(Role::Dialog)
        .name("Delete file?")
        .expect_visible();
    ui.by_role(Role::Button).name("Delete").click();
    assert!(!open.get());
}

#[test]
fn dialog_is_usable_in_a_small_window() {
    let open = signal(true);
    let done = signal(false);
    let mut ui = TestHarness::new(vstack((dialog(open, move || {
        vstack((
            button("first").frame_height(120.),
            button("second").frame_height(120.),
            button("last").on_click(move || done.set(true)),
        ))
    })
    .title("Tall"),)))
    .with_size(320., 200.);
    ui.pump_frame();
    let surface = ui.by_role(Role::Dialog).bounds();
    assert!(surface.x0 >= 0. && surface.x1 <= 320. && surface.y0 >= 0. && surface.y1 <= 200.);
    for _ in 0..2 {
        key(&mut ui, Key::Tab);
    }
    ui.wheel_at(Point::new(160., 100.), 0., -100.);
    ui.by_role(Role::Button).name("last").click();
    assert!(done.get());
}

#[test]
fn a_dialog_whose_view_is_hidden_or_removed_closes_cleanly() {
    let (shown, mounted) = (signal(true), signal(true));
    let open = signal(true);
    let mut ui = TestHarness::new(vstack((
        show(shown, dialog(open, || button("hidden one"))),
        dyn_view(
            move || mounted.get(),
            move |&mounted| {
                mounted.then(|| {
                    // Both signals die with this view.
                    let local = signal(true);
                    let flags = signal((true, 0));
                    let second = flags.slice(|f| &f.0, |f| &mut f.0);
                    vstack((
                        dialog(local, || button("local one")),
                        dialog(second, || button("sliced one")),
                    ))
                })
            },
        ),
    )))
    .with_size(400., 300.);
    ui.pump_frame();
    mounted.set(false);
    ui.pump_frame();
    shown.set(false);
    ui.pump_frame();
    assert!(!ui.has_open_popups());
    assert!(!open.get());
}

#[test]
fn losing_window_focus_keeps_dialogs() {
    let open = signal(true);
    let rows = signal(vec!["Row 0", "Row 1"]);
    let mut ui = TestHarness::new(vstack((dialog(open, move || {
        select(rows, |r| *r).label(|r| *r).test_id("select")
    }),)))
    .with_size(400., 300.);
    ui.pump_frame();
    ui.by_test_id("select").click();
    ui.by_role(Role::ListBoxOption)
        .name("Row 0")
        .expect_visible();
    ui.tree.dismiss_popups();
    ui.pump_frame();
    ui.by_role(Role::ListBoxOption).expect_count(0);
    assert!(open.get());
    ui.by_role(Role::Dialog).expect_visible();
}

#[test]
fn file_dialog_keeps_the_chosen_name_while_entries_move() {
    let entries = signal(vec!["a.txt".to_string(), "b.txt".to_string()]);
    let selected = signal(None::<usize>);
    let mut ui = TestHarness::new(sagui_widgets::file_dialog_view(
        "Open",
        signal(String::new()),
        entries,
        selected,
        |_, _| {},
        |_| {},
    ))
    .with_size(800., 600.);
    assert!(
        ui.drawn_texts().contains(&"Desktop"),
        "the places are listed"
    );
    let at = ui
        .by_role(Role::ListBoxOption)
        .name("b.txt")
        .bounds()
        .center();
    ui.click_at(at);
    assert_eq!(selected.get(), Some(1));

    entries.set(vec!["0.txt".into(), "a.txt".into(), "b.txt".into()]);
    ui.pump_frame();
    assert_eq!(selected.get(), Some(2));
    ui.by_role(Role::ListBoxOption)
        .name("b.txt")
        .expect_selected();

    entries.set(vec!["c.txt".into()]);
    ui.pump_frame();
    assert_eq!(selected.get(), None);
}
