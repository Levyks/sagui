//! The popup layer: anchors, focus, dismissal and the public builder.

use super::*;
use sagui_core::accesskit::Role;
use sagui_core::reactive::signal;
use sagui_core::tree::{
    CloseReason, Cx, Dismiss, ExternalPopupRequest, PopupFocus, PopupHandle, Side, UiTree,
};
use sagui_widgets::{
    MenuItem, PopupPlacement, SimpleDate, button, color_picker, context_menu, date_picker, popup,
    popup_menu, scroll_viewer, text_box, tooltip, vstack,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

fn key(ui: &mut TestHarness, key: Key) {
    ui.press_key(key, Modifiers::empty());
}
fn tab(ui: &mut TestHarness) {
    key(ui, Key::Tab);
}
fn bounds(ui: &mut TestHarness, name: &str) -> Rect {
    ui.by_role(Role::Button).name(name).bounds()
}
fn count(ui: &mut TestHarness, name: &str) -> usize {
    ui.semantics().iter().filter(|n| n.name() == name).count()
}
fn focused(ui: &mut TestHarness, name: &str) -> bool {
    let id = ui.by_role(Role::Button).name(name).resolve().owner;
    ui.focused() == Some(id)
}

type Reasons = Rc<RefCell<Vec<CloseReason>>>;

/// A button that opens a popup configured by `open`, above a second button.
fn opener(open: impl Fn(&mut Cx<'_>, Reasons) + 'static) -> (TestHarness, Reasons) {
    let reasons = Reasons::default();
    let log = reasons.clone();
    let ui = TestHarness::new(vstack((
        button("open").on_click_with(move |cx| open(cx, log.clone())),
        button("behind"),
    )))
    .with_size(400., 300.);
    (ui, reasons)
}

fn open(ui: &mut TestHarness) {
    ui.by_role(Role::Button).name("open").click();
}

fn simple(dismiss: Dismiss) -> (TestHarness, Reasons) {
    opener(move |cx, log| {
        cx.popup(button("inside").on_click_with(|cx| cx.choose_popup()))
            .dismiss(dismiss)
            .on_close(move |r| log.borrow_mut().push(r))
            .open();
    })
}

#[test]
fn every_dismissal_reports_its_reason() {
    let (mut ui, reasons) = simple(Dismiss::Light);
    open(&mut ui);
    key(&mut ui, Key::Escape);
    open(&mut ui);
    ui.click_at(Point::new(390., 290.));
    open(&mut ui);
    ui.by_role(Role::Button).name("inside").click();
    assert!(!ui.has_open_popups());
    open(&mut ui);
    ui.tree.close_popups();
    assert_eq!(
        *reasons.borrow(),
        [
            CloseReason::Escape,
            CloseReason::OutsidePress,
            CloseReason::Chosen,
            CloseReason::Closed
        ]
    );
}

#[test]
fn dismiss_rules_are_honoured() {
    let (mut ui, _) = simple(Dismiss::Escape);
    open(&mut ui);
    ui.click_at(Point::new(390., 290.));
    assert!(ui.has_open_popups());
    key(&mut ui, Key::Escape);
    assert!(!ui.has_open_popups());

    let (mut ui, _) = simple(Dismiss::Manual);
    open(&mut ui);
    ui.click_at(Point::new(390., 290.));
    key(&mut ui, Key::Escape);
    assert!(ui.has_open_popups());
}

#[test]
fn a_handle_closes_its_popup_from_outside_it() {
    let handle = Rc::new(Cell::new(None::<PopupHandle>));
    let set = handle.clone();
    let mut ui = TestHarness::new(vstack((
        button("open").on_click_with(move |cx| {
            let popup = cx
                .popup(button("inside"))
                .dismiss(Dismiss::Manual)
                .gap(100.0);
            set.set(Some(popup.open()));
        }),
        button("close").on_click_with(move |cx| {
            if let Some(h) = handle.get() {
                cx.close_popup_of(h);
            }
        }),
    )))
    .with_size(400., 300.);
    open(&mut ui);
    assert!(ui.has_open_popups());
    ui.by_role(Role::Button).name("close").click();
    assert!(!ui.has_open_popups());
}

#[test]
fn popup_follows_its_anchor_while_it_scrolls_and_closes_out_of_view() {
    let open = signal(false);
    let reasons = Reasons::default();
    let log = reasons.clone();
    let mut ui = TestHarness::new(vstack((scroll_viewer(vstack((
        button("a").frame_height(100.),
        popup(open, button("anchor"), || button("content")).on_close({
            let log = log.clone();
            move |r| log.borrow_mut().push(r)
        }),
        button("z").frame_height(600.),
    )))
    .height(200.),)))
    .with_size(400., 400.);
    open.set(true);
    ui.pump_frame();
    let gap = |ui: &mut TestHarness| bounds(ui, "content").y0 - bounds(ui, "anchor").y1;
    assert!((gap(&mut ui) - 4.).abs() < 0.5);
    let before = bounds(&mut ui, "content");
    ui.wheel_at(Point::new(200., 50.), 0., -1.);
    assert!(bounds(&mut ui, "content").y0 < before.y0 - 20.);
    assert!((gap(&mut ui) - 4.).abs() < 0.5);
    ui.wheel_at(Point::new(200., 50.), 0., -1000.);
    assert!(!ui.has_open_popups() && !open.get());
    assert_eq!(*reasons.borrow(), [CloseReason::OwnerGone]);
}

#[test]
fn moving_a_popup_damages_both_places_and_a_still_one_does_nothing() {
    let open = signal(true);
    let height = signal(40.0);
    let mut ui = TestHarness::new(vstack((
        button("spacer").frame_height(height),
        popup(open, button("anchor"), || button("content")),
    )))
    .with_size(400., 400.);
    ui.pump_frame();
    let before = bounds(&mut ui, "content");
    ui.tree.take_dirty_region();
    ui.tree.layout(Size::new(400., 400.));
    assert_eq!(ui.tree.pending_damage(), None);
    height.set(140.);
    ui.tree.layout(Size::new(400., 400.));
    ui.tree.paint(&mut ui.render_list);
    let damage = ui.tree.pending_damage().expect("partial repaint");
    let after = bounds(&mut ui, "content");
    assert!((after.y0 - before.y0 - 100.).abs() < 0.5);
    assert!(damage.contains(before.center()) && damage.contains(after.center()));
}

#[test]
fn popup_stays_inside_a_narrow_window_as_it_resizes() {
    let open = signal(true);
    let mut ui = TestHarness::new(vstack((
        button("spacer").frame_height(150.),
        popup(open, button("anchor"), || {
            button("content").frame_size(200., 120.)
        }),
    )))
    .with_size(600., 500.);
    ui.pump_frame();
    assert!(bounds(&mut ui, "content").y0 > bounds(&mut ui, "anchor").y1);
    ui.resize(320., 200.);
    let c = bounds(&mut ui, "content");
    assert!(
        c.x0 >= 0. && c.x1 <= 320. && c.y0 >= 0. && c.y1 <= 200.,
        "{c:?}"
    );
    ui.resize(600., 500.);
    assert!((bounds(&mut ui, "content").height() - 120.).abs() < 0.5);
}

#[test]
fn anchored_popups_match_width_align_and_flip_sideways() {
    let (mut ui, _) = opener(|cx, _| {
        cx.popup(button("x")).match_width().open();
    });
    open(&mut ui);
    let (field, x) = (bounds(&mut ui, "open"), bounds(&mut ui, "x"));
    assert!((field.width() - x.width()).abs() < 0.5, "{field:?} {x:?}");

    let mut ui = TestHarness::new(vstack((popup(signal(true), button("anchor"), || {
        button("side").frame_width(80.)
    })
    .placement(PopupPlacement::Left),)))
    .with_size(400., 300.);
    ui.pump_frame();
    let (anchor, side) = (bounds(&mut ui, "anchor"), bounds(&mut ui, "side"));
    // No room on the left and a full width anchor: it slides inside the window.
    assert!(side.x0 >= 0. && side.x1 <= 400., "{anchor:?} {side:?}");

    let (mut ui, _) = opener(|cx, _| {
        cx.popup(button("tall").frame_size(60., 500.))
            .side(Side::Bottom)
            .max_height(90.)
            .open();
    });
    open(&mut ui);
    assert!(bounds(&mut ui, "tall").height() <= 90.5);
}

#[test]
fn keep_owner_popups_take_their_keys_and_leave_typing_to_the_field() {
    let text = signal(String::new());
    let downs = signal(0);
    let mut ui = TestHarness::new(vstack((popup(
        signal(true),
        text_box(text).test_id("field"),
        || button("suggestion"),
    )
    .on_key(move |_, key, _| {
        let mine = key == Key::Down;
        if mine {
            downs.update(|n| *n += 1);
        }
        mine
    }),)))
    .with_size(400., 300.);
    ui.pump_frame();
    let field = ui.by_test_id("field").resolve().owner;
    ui.tree.set_focus(Some(field));
    key(&mut ui, Key::Down);
    ui.type_text("ab");
    assert_eq!(downs.get(), 1);
    assert_eq!(text.get(), "ab");
    assert_eq!(ui.focused(), Some(field));
}

fn picker() -> (TestHarness, Reasons) {
    opener(|cx, log| {
        cx.popup(vstack((button("one"), button("two"))))
            .focus(PopupFocus::MoveInside)
            .on_close(move |r| log.borrow_mut().push(r))
            .open();
    })
}

#[test]
fn move_inside_takes_focus_and_gives_it_back() {
    let (mut ui, _) = picker();
    tab(&mut ui);
    key(&mut ui, Key::Enter);
    assert!(focused(&mut ui, "one"));
    key(&mut ui, Key::Escape);
    assert!(focused(&mut ui, "open"));
}

/// "before", "open", "behind": "open" shows a popup with "one" and "two".
fn picker_between() -> (TestHarness, Reasons) {
    let reasons = Reasons::default();
    let log = reasons.clone();
    let mut ui = TestHarness::new(vstack((
        button("before"),
        button("open").on_click_with(move |cx| {
            let log = log.clone();
            cx.popup(vstack((button("one"), button("two"))))
                .focus(PopupFocus::MoveInside)
                .on_close(move |r| log.borrow_mut().push(r))
                .open();
        }),
        button("behind"),
    )))
    .with_size(400., 300.);
    open(&mut ui);
    assert!(focused(&mut ui, "one"));
    (ui, reasons)
}

fn shift_tab(ui: &mut TestHarness) {
    ui.press_key(Key::Tab, Modifiers::SHIFT);
}

#[test]
fn tab_cycles_a_move_inside_popup_and_leaves_past_its_last_control() {
    let (mut ui, reasons) = picker_between();
    tab(&mut ui);
    assert!(ui.has_open_popups() && focused(&mut ui, "two"));
    shift_tab(&mut ui);
    assert!(ui.has_open_popups() && focused(&mut ui, "one"));
    tab(&mut ui);
    tab(&mut ui);
    assert!(!ui.has_open_popups());
    assert!(focused(&mut ui, "behind"));
    assert_eq!(*reasons.borrow(), [CloseReason::Closed]);
}

#[test]
fn shift_tab_before_the_first_control_leaves_backwards() {
    let (mut ui, _) = picker_between();
    shift_tab(&mut ui);
    assert!(!ui.has_open_popups());
    assert!(focused(&mut ui, "before"));
}

#[test]
fn a_choice_in_a_submenu_reports_chosen_for_the_whole_chain() {
    let (mut ui, reasons) = opener(|cx, log| {
        cx.popup(popup_menu(vec![MenuItem::submenu(
            "sub",
            vec![MenuItem::action("leaf", |_| {})],
        )]))
        .on_close(move |r| log.borrow_mut().push(r))
        .open();
    });
    open(&mut ui);
    ui.by_role(Role::MenuItem).name("sub").click();
    ui.by_role(Role::MenuItem).name("leaf").click();
    assert!(!ui.has_open_popups());
    assert_eq!(*reasons.borrow(), [CloseReason::Chosen]);
}

#[test]
fn tab_ignores_a_keep_owner_popup_and_closes_it() {
    let (mut ui, _) = simple(Dismiss::Light);
    tab(&mut ui);
    key(&mut ui, Key::Enter);
    assert!(ui.has_open_popups() && focused(&mut ui, "open"));
    tab(&mut ui);
    assert!(!ui.has_open_popups());
    assert!(focused(&mut ui, "behind"));
}

#[test]
fn modal_popups_block_everything_behind_and_trap_tab() {
    let (mut ui, _) = opener(|cx, _| {
        cx.popup(vstack((button("one"), button("two"))))
            .focus(PopupFocus::MoveInside)
            .dismiss(Dismiss::Escape)
            .modal()
            .open();
    });
    open(&mut ui);
    assert_eq!(count(&mut ui, "behind"), 0);
    assert_eq!(count(&mut ui, "open"), 0);
    // Where "behind" is, outside the popup's column.
    assert_eq!(ui.hit_test(Point::new(390., 290.)), None);
    for _ in 0..3 {
        assert!(focused(&mut ui, "one") || focused(&mut ui, "two"));
        tab(&mut ui);
    }
    key(&mut ui, Key::Escape);
    assert_eq!(count(&mut ui, "behind"), 1);
    assert!(focused(&mut ui, "open"));
}

#[test]
fn siblings_replace_each_other_and_children_go_with_their_parent() {
    let reasons = Reasons::default();
    let log = reasons.clone();
    let mut ui = TestHarness::new(vstack((popup(signal(true), button("root"), move || {
        let open_child = |name: &'static str, log: Reasons| {
            button(name).on_click_with(move |cx| {
                let log = log.clone();
                cx.popup(button(if name == "a" { "child a" } else { "child b" }))
                    .side(Side::Right)
                    .on_close(move |r| log.borrow_mut().push(r))
                    .open();
            })
        };
        vstack((open_child("a", log.clone()), open_child("b", log.clone()))).frame_width(100.)
    }),)))
    .with_size(400., 300.);
    ui.pump_frame();
    ui.by_role(Role::Button).name("a").click();
    let b = ui.by_role(Role::Button).name("b").resolve().owner;
    ui.tree.set_focus(Some(b));
    key(&mut ui, Key::Enter);
    assert_eq!(count(&mut ui, "child a"), 0);
    assert_eq!(count(&mut ui, "child b"), 1);
    assert_eq!(count(&mut ui, "a"), 1);
    ui.tree.close_popups();
    assert_eq!(*reasons.borrow(), [CloseReason::Closed; 2]);
}

#[test]
fn tooltip_over_a_menu_leaves_it_open() {
    let mut ui = TestHarness::new(vstack((
        tooltip(button("help"), "Helpful tip")
            .delay(std::time::Duration::ZERO)
            .test_id("help"),
        context_menu(
            button("area").frame_height(100.),
            vec![MenuItem::action("row", |_| {})],
        ),
    )))
    .with_size(400., 300.);
    ui.right_click_at(Point::new(30., 100.));
    let help = bounds(&mut ui, "help");
    ui.move_to(Point::new(help.x0 + 3., help.center().y));
    assert_eq!(count(&mut ui, "Helpful tip"), 1);
    assert_eq!(count(&mut ui, "row"), 1);
}

#[test]
fn openers_report_expanded_and_controls_their_popup() {
    let (mut ui, _) = simple(Dismiss::Light);
    let node = ui.by_role(Role::Button).name("open").resolve();
    assert_eq!(node.node.is_expanded(), None);
    open(&mut ui);
    let node = ui.by_role(Role::Button).name("open").resolve().node;
    assert_eq!(node.is_expanded(), Some(true));
    let controlled = node.controls();
    assert_eq!(controlled.len(), 1);
    assert!(ui.semantics().iter().any(|n| n.id == controlled[0]));
}

#[test]
fn external_popups_are_requested_from_the_host() {
    let mut ui = TestHarness::new(context_menu(
        button("area").frame_height(200.),
        vec![MenuItem::submenu(
            "more",
            vec![MenuItem::action("leaf", |_| {})],
        )],
    ))
    .with_size(400., 300.);
    ui.tree.set_external_popups(true);
    ui.right_click_at(Point::new(30., 30.));
    let mut requests = ui.tree.take_external_popup_requests();
    let Some(ExternalPopupRequest::Open { origin, builder }) = requests.pop() else {
        panic!("no popup requested");
    };
    assert_eq!(origin, Point::new(30., 30.));
    assert!(!ui.has_open_popups());

    // The menu in its own window.
    let mut tree = UiTree::new();
    tree.set_external_popups(true);
    let root = tree.mount(builder);
    tree.set_root(root);
    tree.layout(Size::new(200., 100.));
    let send = |tree: &mut UiTree, key| {
        tree.dispatch_event(&Event::KeyDown {
            key,
            modifiers: Modifiers::empty(),
        });
    };
    send(&mut tree, Key::Down);
    send(&mut tree, Key::Right);
    assert!(matches!(
        tree.take_external_popup_requests()[..],
        [ExternalPopupRequest::Open { .. }]
    ));
}

#[test]
fn fixed_pickers_scroll_in_a_small_window() {
    let date = signal(SimpleDate::new(2026, 3, 10));
    let mut ui = TestHarness::new(vstack((
        date_picker(date).test_id("date"),
        color_picker(signal(sagui_core::color::Color::WHITE)),
    )))
    .with_size(320., 200.);
    ui.by_role(Role::Button).name("Open calendar").click();
    let popup = ui.by_role(Role::ScrollView).bounds();
    assert!(popup.y0 >= 0. && popup.y1 <= 200., "{popup:?}");
    ui.wheel_at(popup.center(), 0., -100.);
    // The last week is in view now; pick a day in it.
    ui.by_role(Role::GridCell)
        .name("Tuesday, 31 March 2026")
        .click();
    assert!(date.get().day > 20, "{:?}", date.get());
    assert!(!ui.has_open_popups());
}

#[test]
fn a_press_inside_a_popup_that_keeps_focus_on_the_opener_leaves_it_there() {
    let pressed = Rc::new(Cell::new(0));
    let count = pressed.clone();
    let (mut ui, _) = opener(move |cx, _| {
        let count = count.clone();
        cx.popup(button("inside").on_click(move || count.set(count.get() + 1)))
            .open();
    });
    tab(&mut ui);
    key(&mut ui, Key::Enter);
    ui.by_role(Role::Button).name("inside").click();
    assert_eq!(pressed.get(), 1, "the press still works");
    assert!(focused(&mut ui, "open"));
    let at = bounds(&mut ui, "inside").center();
    ui.dispatch(Event::PointerDown {
        pos: at,
        button: MouseButton::Right,
        modifiers: Modifiers::empty(),
        click_count: 1,
    });
    assert!(focused(&mut ui, "open"), "a right press too");
}

#[test]
fn a_text_field_inside_such_a_popup_still_takes_the_focus() {
    let text = signal(String::new());
    let (mut ui, _) = opener(move |cx, _| {
        cx.popup(vstack((text_box(text), button("after")))).open();
    });
    tab(&mut ui);
    key(&mut ui, Key::Enter);
    ui.by_role(Role::TextInput).click();
    ui.type_text("abc");
    assert_eq!(text.get(), "abc");
    // With the focus inside, the popup's own controls take it as usual.
    ui.by_role(Role::Button).name("after").click();
    assert!(focused(&mut ui, "after"));
}
