//! How the pieces of the tree work together: update order, popups, focus,
//! gestures and what views that come and go leave behind.

use super::*;
use sagui_core::event::{Event, Key, Modifiers, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::NodeId;
use sagui_core::reactive::{Effect, memo, signal};
use sagui_core::render::{PaintCx, RenderList};
use sagui_core::style::Theme;
use sagui_core::touch::TouchPhase;
use sagui_core::tree::{Cx, NodeFlags, PopupOptions, TreeLayoutCx, UiTree, View, Widget};
use sagui_widgets::{SimpleDate, calendar, multi_line_text_box};
use sagui_widgets::{
    button, dialog, dyn_view, for_each, label, scroll_handle, scroll_viewer, vstack,
};
use smallvec::SmallVec;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

fn quiet(ui: &mut TestHarness) -> bool {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ui.pump_frame())).is_ok()
}

#[test]
fn a_child_is_not_asked_before_the_parent_that_removes_it() {
    // The number of views before decides the ids, and so the order of the map.
    for before in 0..40usize {
        let user = signal(Some(String::from("ana")));
        let mut ui = TestHarness::new(vstack((
            for_each(move || (0..before).collect::<Vec<_>>(), |_, _| label("x")),
            dyn_view(
                move || user.get().is_some(),
                move |some| some.then(|| label(move || user.get().unwrap())),
            ),
        )));
        user.set(None);
        assert!(quiet(&mut ui), "{before} views before");
    }
}

#[test]
fn a_popup_goes_with_its_opener_before_what_is_in_it_is_asked() {
    for before in 0..40usize {
        let user = signal(Some(String::from("ana")));
        let mut ui = TestHarness::new(vstack((
            for_each(move || (0..before).collect::<Vec<_>>(), |_, _| label("x")),
            dyn_view(
                move || user.get().is_some(),
                move |some| {
                    some.then(|| {
                        button("open").on_click_with(move |cx| {
                            cx.popup(label(move || user.get().unwrap())).open();
                        })
                    })
                },
            ),
        )));
        let open = ui.tree.semantics();
        let open = open.iter().find(|n| n.name() == "open").unwrap().bounds;
        ui.click_at(open.center());
        assert!(ui.tree.has_open_popups());
        user.set(None);
        assert!(quiet(&mut ui), "{before} views before");
        assert!(!ui.tree.has_open_popups());
    }
}

/// What the reactivity guide says to do in a row.
#[test]
fn a_memo_and_an_effect_of_a_row_that_read_with_get_outlive_it_quietly() {
    let items = signal(vec![1, 2, 3]);
    let mut ui = TestHarness::new(vstack((dyn_view(
        move || items.with(Vec::len),
        move |&len| {
            let i = len - 1;
            let name = memo(move || items.with(|v| v.get(i).copied()));
            Effect::new(move || {
                items.with(|v| v.get(i).copied());
            });
            label(move || format!("{:?}", name.get()))
        },
    ),)));
    items.update(|v| {
        v.pop();
    });
    assert!(quiet(&mut ui));
    assert!(ui.drawn_texts().contains(&"Some(2)"));
}

/// A popup and a dialog that open in the middle of a drag, from a timer or from
/// the target under it, leave the preview where it is and on top.
#[test]
fn what_opens_during_a_drag_leaves_the_preview() {
    for from_target in [false, true] {
        let ask = signal(false);
        let ends = Rc::new(RefCell::new(Vec::new()));
        let e = ends.clone();
        let mut ui = TestHarness::new(vstack((
            button("source")
                .draggable(|| 7u32)
                .drag_preview(|| label("ghost"))
                .on_drag_end(move |effect| e.borrow_mut().push(effect)),
            button("over").on_click_with(|cx| {
                cx.popup(label("menu")).open();
            }),
            label("target")
                .height(200.0)
                .on_drop(|_: u32, _| {})
                .on_drag_over(move |over| {
                    if over && from_target {
                        ask.set(true);
                    }
                }),
            dialog(ask, || label("question")),
        )));
        let from = ui.button("source").center();
        let opener = ui.button("over").resolve().owner;
        ui.press_at(from);
        let over = ui.by_text("target").center();
        ui.move_to(Point::new(from.x + 20.0, from.y));
        ui.move_to(over);
        ui.pump_frame();
        let anchor = Point::new(5.0, 250.0);
        ui.tree
            .show_popup(Some(opener), anchor, PopupOptions::new(), label("menu"));
        ask.set(true);
        ui.pump_frame();
        ui.move_to(Point::new(over.x + 1.0, over.y));
        ui.pump_frame();

        assert!(ui.tree.is_dragging());
        let texts = ui.drawn_texts();
        let at = |name: &str| texts.iter().position(|t| *t == name);
        let ghost = at("ghost").unwrap_or_else(|| panic!("no preview in {texts:?}"));
        assert!(at("menu") < Some(ghost) && at("question") < Some(ghost));
        ui.release_at(over);
        assert_eq!(ends.borrow().len(), 1);
    }
}

type Ids = Rc<RefCell<Vec<NodeId>>>;
type Heard = Rc<RefCell<Vec<(usize, bool)>>>;

/// A focusable box that says what it hears, and moves focus when it hears
/// `moves.0`: to the box numbered `moves.1`, or nowhere.
struct Probe {
    me: usize,
    ids: Ids,
    heard: Heard,
    /// Which boxes were last painted as the focused one.
    flagged: Rc<RefCell<[bool; 3]>>,
    moves: Option<(bool, Option<usize>)>,
}

impl View for Probe {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let ids = self.ids.clone();
        let id = tree.insert_widget(self, SmallVec::new());
        ids.borrow_mut().push(id);
        id
    }
}

impl Widget for Probe {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }
    fn measure(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], c: BoxConstraints) -> Size {
        c.constrain(Size::new(20.0, 20.0))
    }
    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, flags: NodeFlags) {
        self.flagged.borrow_mut()[self.me] = flags.contains(NodeFlags::FOCUSED);
    }
    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, _: Rect, _: NodeFlags) -> Propagation {
        let gained = match event {
            Event::FocusGained => true,
            Event::FocusLost => false,
            _ => return Propagation::Continue,
        };
        self.heard.borrow_mut().push((self.me, gained));
        if let Some((_, to)) = self.moves.take_if(|(on, _)| *on == gained) {
            match to {
                Some(to) => cx.focus(self.ids.borrow()[to]),
                None => cx.clear_focus(),
            }
        }
        Propagation::Continue
    }
}

#[test]
fn a_handler_that_moves_focus_wins_and_every_gain_has_its_loss() {
    // Who moves it on hearing what, and where focus ends up after 0 then 1.
    for (who, on, to, ends) in [
        (0, false, Some(2), Some(2)),
        (0, false, Some(0), Some(0)),
        (0, false, None, None),
        (1, true, Some(2), Some(2)),
        (1, true, Some(0), Some(0)),
        (1, true, None, None),
    ] {
        let ids = Ids::default();
        let heard = Heard::default();
        let flagged = Rc::<RefCell<[bool; 3]>>::default();
        let probe = |me| Probe {
            flagged: flagged.clone(),
            me,
            ids: ids.clone(),
            heard: heard.clone(),
            moves: (me == who).then_some((on, to)),
        };
        let mut ui = TestHarness::new(vstack((probe(0), probe(1), probe(2))));
        let id = ids.borrow().clone();
        ui.tree.set_focus(Some(id[0]));
        ui.tree.set_focus(Some(id[1]));
        ui.pump_frame();
        let case = format!("box {who} on {on} to {to:?}: {:?}", heard.borrow());
        assert_eq!(ui.tree.focused(), ends.map(|i: usize| id[i]), "{case}");
        for box_ in 0..3 {
            let mine: Vec<bool> = heard
                .borrow()
                .iter()
                .filter(|(who, _)| *who == box_)
                .map(|&(_, gained)| gained)
                .collect();
            let held = ends == Some(box_);
            assert!(
                mine.iter().enumerate().all(|(i, &g)| g == (i % 2 == 0))
                    && (mine.len() % 2 == 1) == held,
                "{case}"
            );
            assert_eq!(flagged.borrow()[box_], held, "box {box_}, {case}");
        }
    }
}

#[test]
fn a_focus_scope_goes_with_its_root() {
    let shown = signal(true);
    let mut ui = TestHarness::new(vstack((
        button("outside"),
        button("other"),
        dyn_view(
            move || shown.get(),
            |&shown| shown.then(|| vstack((button("inside"),))),
        ),
    )));
    let inside = ui.button("inside").resolve().owner;
    // The vstack around it: the only child of the dyn_view's node.
    let top = ui.tree.children_of(ui.tree.root().unwrap());
    let root = ui.tree.children_of(top[2])[0];
    assert_eq!(ui.tree.children_of(root)[0], inside);
    ui.tree.push_focus_scope(root);
    ui.tree.set_focus(Some(inside));
    shown.set(false);
    ui.pump_frame();
    for name in ["outside", "other", "outside"] {
        ui.press_key(Key::Tab, Modifiers::empty());
        let id = ui.button(name).resolve().owner;
        assert_eq!(ui.tree.focused(), Some(id), "{name}");
    }
}

/// Takes every finger pan for itself and writes down what it is sent.
struct Panner(Rc<RefCell<Vec<&'static str>>>);

impl View for Panner {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(self, SmallVec::new())
    }
}

impl Widget for Panner {
    fn measure(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], c: BoxConstraints) -> Size {
        c.constrain(Size::new(200.0, 100.0))
    }
    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}
    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, _: Rect, _: NodeFlags) -> Propagation {
        let heard = match event {
            Event::PointerPan { .. } => {
                cx.capture_pan();
                "pan"
            }
            Event::PanEnd { .. } => "end",
            Event::PointerCancel => "cancel",
            _ => return Propagation::Continue,
        };
        self.0.borrow_mut().push(heard);
        Propagation::Stop
    }
}

#[test]
fn a_captured_pan_is_cancelled_when_its_widget_cannot_be_used() {
    for how in ["disabled", "removed", "covered"] {
        let off = signal(false);
        let heard = Rc::new(RefCell::new(Vec::new()));
        let h = heard.clone();
        let scroll = scroll_handle();
        let mut ui = TestHarness::new(
            scroll_viewer(vstack((
                dyn_view(
                    move || how == "removed" && off.get(),
                    move |&gone| (!gone).then(|| Panner(h.clone())),
                )
                .enabled(move || !(how == "disabled" && off.get())),
                label("below").height(1000.0),
                dialog(if how == "covered" { off } else { signal(false) }, || {
                    label("over")
                }),
            )))
            .scroll_handle(scroll),
        )
        .with_size(200.0, 300.0);
        let pan = |ui: &mut TestHarness, phase, y| {
            ui.advance_time(Duration::from_millis(10));
            ui.touch(phase, 0, Point::new(50.0, y));
        };
        pan(&mut ui, TouchPhase::Started, 90.0);
        for y in [70.0, 50.0] {
            pan(&mut ui, TouchPhase::Moved, y);
        }
        assert_eq!(heard.borrow().last(), Some(&"pan"), "{how}");
        off.set(true);
        ui.pump_frame();
        assert_eq!(heard.borrow().last(), Some(&"cancel"), "{how}");
        let told = heard.borrow().len();
        for y in [30.0, 10.0] {
            pan(&mut ui, TouchPhase::Moved, y);
        }
        pan(&mut ui, TouchPhase::Ended, 10.0);
        ui.advance_time(Duration::from_millis(200));
        assert_eq!(heard.borrow().len(), told, "{how}: {:?}", heard.borrow());
        assert_eq!(scroll.offset().y, 0.0, "{how}: the page took the finger");
    }
}

#[test]
fn a_theme_that_computes_no_number_does_not_stop_the_program() {
    let day = signal(SimpleDate::new(2026, 1, 1));
    let mut ui = TestHarness::new(vstack((calendar(day),)));
    let mut theme = Theme::default();
    theme.metrics.control_height = f32::NAN;
    theme.metrics.row_height = f32::NAN;
    ui.tree.set_theme(theme);
    ui.pump_frame();
}

#[test]
fn a_text_area_with_lines_of_no_height_does_not_stop_the_program() {
    let text = signal(String::from("one\ntwo"));
    let mut ui = TestHarness::new(vstack((multi_line_text_box(text),)));
    let mut theme = Theme::default();
    for style in [&mut theme.typography.body, &mut theme.typography.label] {
        (style.size, style.line_height) = (0.0, 0.0);
    }
    ui.tree.set_theme(theme);
    ui.pump_frame();
}

/// The window moves to a screen of another scale while something is dragged.
#[test]
fn a_drag_goes_on_when_the_scale_changes() {
    let drops = Rc::new(RefCell::new(Vec::new()));
    let d = drops.clone();
    let mut ui = TestHarness::new(vstack((
        button("source")
            .draggable(|| 7u32)
            .drag_preview(|| label("ghost")),
        label("target")
            .height(100.0)
            .on_drop(move |item: u32, _| d.borrow_mut().push(item)),
    )));
    let from = ui.button("source").center();
    let to = ui.by_text("target").center();
    ui.press_at(from);
    ui.move_to(Point::new(from.x + 20.0, from.y));
    ui.tree.set_dpi_scale(2.0);
    ui.pump_frame();
    assert!(ui.tree.is_dragging());
    ui.move_to(to);
    assert!(ui.drawn_texts().contains(&"ghost"));
    ui.release_at(to);
    assert_eq!(*drops.borrow(), [7]);
    assert!(!ui.tree.is_dragging() && !ui.tree.has_open_popups());
}

/// A minimized window.
#[test]
fn a_window_of_no_size_lays_out_paints_and_takes_keys() {
    let open = signal(false);
    let text = signal(String::from("some words"));
    let mut ui = TestHarness::new(vstack((
        button("go").with_tooltip("tip"),
        multi_line_text_box(text),
        dialog(open, || label("question")),
    )));
    for size in [Size::ZERO, Size::new(0.0, 300.0), Size::new(300.0, 0.0)] {
        for dialog_open in [false, true] {
            open.set(dialog_open);
            for key in [Key::Tab, Key::Enter, Key::Down, Key::Escape] {
                ui.tree.process_reactive_updates();
                ui.tree.layout(size);
                ui.tree.paint(&mut RenderList::new());
                ui.tree.dispatch_event(&Event::KeyDown {
                    key,
                    modifiers: Modifiers::empty(),
                });
            }
        }
    }
    open.set(false);
    ui.pump_frame();
    assert!(ui.drawn_texts().contains(&"go"));
}
