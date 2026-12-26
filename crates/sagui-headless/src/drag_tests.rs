//! Drag and drop, file drops and long presses, driven as a user would.
use super::TestHarness;
use sagui_core::event::{DragDropEffects, DropInfo, Event, Key, Modifiers, Propagation};
use sagui_core::geometry::{BoxConstraints, Point, Rect, Size};
use sagui_core::id::NodeId;
use sagui_core::reactive::{RwSignal, signal};
use sagui_core::render::PaintCx;
use sagui_core::system::PickedFile;
use sagui_core::touch::TouchPhase;
use sagui_core::tree::{CursorType, Cx, DragSource, NodeFlags, TreeLayoutCx, UiTree, View, Widget};
use sagui_widgets::{
    button, drop_zone, hsplitter, label, scroll_handle, scroll_viewer, slider, text_box, vstack,
};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

#[derive(Debug, PartialEq)]
struct Item(u32);

type Log<T> = Rc<RefCell<Vec<T>>>;

fn log<T>() -> Log<T> {
    Rc::default()
}

/// A source button over a target label, and what the target was given.
struct Board {
    ui: TestHarness,
    drops: Log<(u32, DropInfo)>,
    ends: Log<Option<DragDropEffects>>,
    clicks: RwSignal<u32>,
    over: RwSignal<bool>,
}

fn board() -> Board {
    let drops = log::<(u32, DropInfo)>();
    let ends = log::<Option<DragDropEffects>>();
    let clicks = signal(0);
    let over = signal(false);
    let (d, e) = (drops.clone(), ends.clone());
    let view = vstack((
        button("A")
            .on_click(move || clicks.update(|c| *c += 1))
            .draggable(|| Item(7))
            .drag_effects(DragDropEffects::MOVE | DragDropEffects::COPY)
            .on_drag_end(move |effect| e.borrow_mut().push(effect)),
        label("target")
            .height(60.0)
            .test_id("target")
            .on_drop(move |item: Item, info| d.borrow_mut().push((item.0, info)))
            .on_drag_over(move |value| over.set(value)),
        label("elsewhere").height(60.0),
    ));
    Board {
        ui: TestHarness::new(view),
        drops,
        ends,
        clicks,
        over,
    }
}

impl Board {
    fn source(&mut self) -> Point {
        self.ui.button("A").center()
    }
    fn target(&mut self) -> Point {
        self.ui.by_test_id("target").center()
    }
}

#[test]
fn a_dragged_value_reaches_the_target_of_its_type_and_the_source_hears_of_it() {
    let mut b = board();
    let to = b.target();
    b.ui.button("A").drag_to(to);
    let drops = b.drops.borrow();
    assert_eq!(drops.len(), 1);
    assert_eq!(drops[0].0, 7);
    assert_eq!(drops[0].1.effect, DragDropEffects::MOVE);
    let bounds = b.ui.by_test_id("target").resolve().bounds;
    assert_eq!(drops[0].1.position, to - bounds.origin().to_vec2());
    assert_eq!(*b.ends.borrow(), [Some(DragDropEffects::MOVE)]);
    assert_eq!(b.clicks.get(), 0, "a drag is not a click");
    assert!(!b.ui.is_dragging());
    assert!(!b.ui.has_open_popups(), "the preview is gone");
}

#[test]
fn a_press_that_barely_moves_is_still_a_click() {
    let mut b = board();
    let from = b.source();
    b.ui.drag(from, from + (2.0, 1.0));
    assert_eq!(b.clicks.get(), 1);
    assert!(b.ends.borrow().is_empty());
}

#[test]
fn the_preview_follows_and_the_cursor_and_target_show_whether_a_drop_would_work() {
    let mut b = board();
    let (from, to) = (b.source(), b.target());
    b.ui.press_at(from);
    assert!(!b.ui.is_dragging());
    b.ui.move_to(from + (20.0, 0.0));
    assert!(b.ui.is_dragging());
    assert!(b.ui.has_open_popups());
    assert_eq!(b.ui.tree.active_cursor(), CursorType::NotAllowed);
    let first = chip_origin(&b.ui);
    b.ui.move_to(to);
    assert_eq!(b.ui.tree.active_cursor(), CursorType::Grabbing);
    assert!(b.over.get());
    assert_ne!(chip_origin(&b.ui), first);
    b.ui.release_at(to);
    assert!(!b.over.get());
    assert!(!b.ui.has_open_popups());
}

/// Where the chip's text is drawn: the last "A" in paint order.
fn chip_origin(ui: &TestHarness) -> Point {
    let runs = ui.text_runs();
    let chips: Vec<_> = runs.iter().filter(|r| r.text == "A").collect();
    assert_eq!(chips.len(), 2, "the button and the preview");
    chips[1].bounds.origin()
}

#[test]
fn escape_and_pointer_cancel_end_the_drag_without_a_drop() {
    for cancel in [
        Event::KeyDown {
            key: Key::Escape,
            modifiers: Modifiers::empty(),
        },
        Event::PointerCancel,
    ] {
        let mut b = board();
        let (from, to) = (b.source(), b.target());
        b.ui.press_at(from);
        b.ui.move_to(to);
        b.ui.dispatch(cancel);
        assert!(!b.ui.is_dragging());
        assert!(!b.over.get());
        b.ui.release_at(to);
        assert!(b.drops.borrow().is_empty());
        assert_eq!(*b.ends.borrow(), [None]);
        assert_eq!(b.clicks.get(), 0);
    }
}

#[test]
fn a_window_losing_focus_cancels() {
    let mut b = board();
    let (from, to) = (b.source(), b.target());
    b.ui.press_at(from);
    b.ui.move_to(to);
    b.ui.tree.cancel_drag();
    assert_eq!(*b.ends.borrow(), [None]);
}

#[test]
fn a_drop_on_nothing_reports_no_effect() {
    let mut b = board();
    let to = b.ui.by_text("elsewhere").center();
    b.ui.button("A").drag_to(to);
    assert!(b.drops.borrow().is_empty());
    assert_eq!(*b.ends.borrow(), [None]);
}

#[test]
fn keys_pick_among_the_allowed_effects() {
    for (keys, effect) in [
        (Modifiers::CTRL, DragDropEffects::COPY),
        (Modifiers::SHIFT, DragDropEffects::MOVE),
        // Links are not allowed here, so the usual effect stands.
        (Modifiers::CTRL | Modifiers::SHIFT, DragDropEffects::MOVE),
    ] {
        let mut b = board();
        let (from, to) = (b.source(), b.target());
        b.ui.drag_with_modifiers(from, to, keys);
        assert_eq!(*b.ends.borrow(), [Some(effect)], "{keys:?}");
    }
}

#[test]
fn targets_match_by_type_and_may_refuse_a_value() {
    let taken = log::<&str>();
    let target = |name: &'static str, taken: Log<&'static str>| {
        label(name)
            .height(40.0)
            .on_drop(move |_: Item, _| taken.borrow_mut().push(name))
    };
    let strings = log::<String>();
    let s = strings.clone();
    let view = vstack((
        label("source").draggable(|| Item(1)),
        label("text only")
            .height(40.0)
            .on_drop(move |v: String, _| s.borrow_mut().push(v)),
        target("picky", taken.clone()).accept_drop(|item: &Item| item.0 > 1),
        target("any", taken.clone()),
        target("copies", taken.clone()).drop_effects(DragDropEffects::COPY),
        // The outer view takes what the inner one refuses.
        vstack((target("inner", taken.clone()).accept_drop(|_: &Item| false),)).on_drop({
            let taken = taken.clone();
            move |_: Item, _| taken.borrow_mut().push("outer")
        }),
    ));
    let mut ui = TestHarness::new(view);
    for name in ["text only", "picky", "any", "copies", "inner"] {
        let to = ui.by_text(name).center();
        ui.by_text("source").drag_to(to);
    }
    assert_eq!(*taken.borrow(), ["any", "outer"]);
    assert!(strings.borrow().is_empty());
}

#[test]
fn a_view_is_not_dropped_into_itself_and_disabled_targets_take_nothing() {
    let drops = log::<u32>();
    let (d, e) = (drops.clone(), drops.clone());
    let view = vstack((
        label("card")
            .height(60.0)
            .draggable(|| Item(1))
            .on_drop(move |i: Item, _| d.borrow_mut().push(i.0)),
        label("off")
            .height(60.0)
            .on_drop(move |i: Item, _| e.borrow_mut().push(i.0))
            .enabled(false),
    ));
    let mut ui = TestHarness::new(view);
    let from = ui.by_text("card").center();
    ui.drag(from, from + (40.0, 10.0));
    let off = ui.by_text("off").resolve().bounds.center();
    ui.drag(from, off);
    assert!(drops.borrow().is_empty());
}

#[test]
fn a_gap_in_a_dragged_or_receiving_column_counts() {
    let drops = log::<u32>();
    let d = drops.clone();
    let view = vstack((
        vstack((label("a"), label("b")))
            .spacing(30.0)
            .test_id("from")
            .draggable(|| Item(3)),
        vstack((label("c"), label("d")))
            .spacing(30.0)
            .test_id("to")
            .on_drop(move |i: Item, _| d.borrow_mut().push(i.0)),
    ));
    let mut ui = TestHarness::new(view);
    let gap = |ui: &mut TestHarness, id| ui.by_test_id(id).center();
    let (from, to) = (gap(&mut ui, "from"), gap(&mut ui, "to"));
    ui.drag(from, to);
    assert_eq!(*drops.borrow(), [3]);
}

#[test]
fn sliders_text_boxes_and_splitters_inside_a_draggable_view_keep_their_presses() {
    let value = signal(0.0);
    let text = signal(String::from("some words here"));
    let ratio = signal(0.5);
    let view = vstack((
        slider(value, 0.0, 100.0).width(200.0),
        text_box(text).width(200.0),
        hsplitter(ratio, label("l"), label("r")).height(40.0),
    ))
    .draggable(|| Item(1));
    let mut ui = TestHarness::new(view);
    let slider = ui
        .by_role(sagui_core::accesskit::Role::Slider)
        .resolve()
        .bounds;
    let text = ui
        .by_role(sagui_core::accesskit::Role::TextInput)
        .resolve()
        .bounds;
    let from = Point::new(slider.x0 + 10.0, slider.center().y);
    ui.press_at(from);
    ui.move_to(from + (80.0, 0.0));
    assert!(!ui.is_dragging(), "slider");
    ui.release_at(from + (80.0, 0.0));
    assert!(value.get() > 0.0);

    let from = Point::new(text.x0 + 12.0, text.center().y);
    ui.press_at(from);
    ui.move_to(from + (60.0, 0.0));
    assert!(!ui.is_dragging(), "text selection");
    ui.release_at(from + (60.0, 0.0));

    let width = ui.by_text("l").resolve().bounds;
    let right = ui.by_text("r").resolve().bounds;
    let bar = Point::new((width.x1 + right.x0) * 0.5, right.center().y);
    ui.press_at(bar);
    ui.move_to(bar + (50.0, 0.0));
    assert!(!ui.is_dragging(), "splitter");
    ui.release_at(bar + (50.0, 0.0));
    assert_ne!(ratio.get(), 0.5);
}

#[test]
fn a_scroll_bar_inside_a_draggable_view_keeps_its_press() {
    let handle = scroll_handle();
    let view = scroll_viewer(vstack(
        (0..20)
            .map(|i| label(format!("row {i}")).height(20.0))
            .collect::<Vec<_>>(),
    ))
    .scroll_handle(handle)
    .height(100.0)
    .test_id("scroll")
    .draggable(|| Item(1));
    let mut ui = TestHarness::new(view).with_size(200.0, 100.0);
    let b = ui.tree.bounds(ui.tree.root().unwrap()).unwrap();
    // Both on the thumb and on the empty track below it.
    for y in [10.0, 80.0] {
        let from = Point::new(b.x1 - 4.0, y);
        ui.press_at(from);
        ui.move_to(from + (0.0, 15.0));
        assert!(!ui.is_dragging(), "{y}");
        ui.release_at(from + (0.0, 15.0));
    }
    assert!(handle.offset().y > 0.0);
}

#[test]
fn a_custom_preview_replaces_the_chip() {
    let view = label("source")
        .draggable(|| Item(1))
        .drag_preview(|| label("three things"));
    let mut ui = TestHarness::new(view);
    let from = ui.by_text("source").center();
    ui.press_at(from);
    ui.move_to(from + (30.0, 30.0));
    assert!(ui.drawn_texts().contains(&"three things"));
    ui.release_at(from + (30.0, 30.0));
    assert!(!ui.drawn_texts().contains(&"three things"));
}

fn long_list(handle: sagui_widgets::ScrollHandle) -> TestHarness {
    let view = vstack((
        label("source").height(20.0).draggable(|| Item(1)),
        scroll_viewer(vstack(
            (0..100)
                .map(|i| {
                    label(format!("row {i}"))
                        .height(20.0)
                        .on_drop(|_: Item, _| {})
                })
                .collect::<Vec<_>>(),
        ))
        .scroll_handle(handle)
        .height(200.0),
    ));
    TestHarness::new(view).with_size(300.0, 300.0)
}

#[test]
fn a_drag_held_near_the_edge_of_a_scroll_view_scrolls_it_faster_nearer_the_edge() {
    let travel = |y: f64| {
        let handle = scroll_handle();
        let mut ui = long_list(handle);
        let from = ui.by_text("source").center();
        ui.press_at(from);
        ui.move_to(Point::new(100.0, y));
        for _ in 0..20 {
            ui.advance_time(Duration::from_millis(16));
        }
        let at = handle.offset().y;
        // Held still, the content goes on moving under the pointer.
        assert!(ui.is_dragging());
        ui.tree.cancel_drag();
        ui.advance_time(Duration::from_millis(100));
        assert_eq!(handle.offset().y, at, "nothing scrolls after the drag");
        at
    };
    let middle = travel(120.0);
    let near = travel(190.0);
    let edge = travel(215.0);
    assert_eq!(middle, 0.0);
    assert!(near > 0.0 && edge > near, "{near} {edge}");
}

#[test]
fn an_idle_drag_wants_no_frames() {
    let mut ui = long_list(scroll_handle());
    let from = ui.by_text("source").center();
    ui.press_at(from);
    ui.move_to(Point::new(100.0, 120.0));
    let frames = ui.frames_rendered();
    for _ in 0..10 {
        ui.advance_time(Duration::from_millis(16));
    }
    assert_eq!(ui.frames_rendered(), frames);
}

#[test]
fn a_finger_drags_after_resting_and_pans_otherwise() {
    let mut b = board();
    let (from, to) = (b.source(), b.target());
    b.ui.touch(TouchPhase::Started, 0, from);
    b.ui.touch(TouchPhase::Moved, 0, to);
    b.ui.touch(TouchPhase::Ended, 0, to);
    assert!(b.drops.borrow().is_empty(), "a quick swipe does not drag");

    b.ui.touch(TouchPhase::Started, 0, from);
    b.ui.advance_time(Duration::from_millis(600));
    assert!(b.ui.is_dragging());
    b.ui.touch(TouchPhase::Moved, 0, to);
    b.ui.touch(TouchPhase::Ended, 0, to);
    assert_eq!(b.drops.borrow().len(), 1);
    assert_eq!(b.clicks.get(), 0);

    b.ui.tap_at(from);
    assert_eq!(b.clicks.get(), 1);
}

#[test]
fn a_finger_lifted_without_moving_after_a_long_press_drops_nothing() {
    let mut b = board();
    let from = b.source();
    b.ui.touch(TouchPhase::Started, 0, from);
    b.ui.advance_time(Duration::from_millis(600));
    b.ui.touch(TouchPhase::Ended, 0, from);
    assert!(!b.ui.is_dragging());
    assert_eq!(*b.ends.borrow(), [None]);
    assert_eq!(b.clicks.get(), 0);
}

#[test]
fn a_cancelled_touch_cancels_the_drag() {
    let mut b = board();
    let from = b.source();
    b.ui.touch(TouchPhase::Started, 0, from);
    b.ui.advance_time(Duration::from_millis(600));
    b.ui.touch(TouchPhase::Cancelled, 0, from);
    assert!(!b.ui.is_dragging());
    assert_eq!(*b.ends.borrow(), [None]);
}

/// Three rows drawn by one widget that reorders them, as a data widget would.
struct Rows {
    seen: Log<String>,
    line: Option<usize>,
}

impl Rows {
    fn row(&self, pos: Point, bounds: Rect) -> usize {
        ((pos.y - bounds.y0) / 30.0) as usize
    }
}

impl Widget for Rows {
    fn measure(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], c: BoxConstraints) -> Size {
        c.constrain(Size::new(200.0, 90.0))
    }
    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}
    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, bounds: Rect, _: NodeFlags) -> Propagation {
        let mut seen = self.seen.borrow_mut();
        match event {
            Event::PointerDown { pos, .. } => {
                let row = self.row(*pos, bounds);
                cx.start_drag(DragSource::new(Item(row as u32)).label(format!("row {row}")));
            }
            Event::DragStart => seen.push("start".into()),
            Event::DragOver(drag) if drag.data.is::<Item>() => {
                let row = self.row(drag.pos, bounds);
                // The last row refuses.
                if row < 2 {
                    cx.allow_drop(drag.effect);
                    self.line = Some(row);
                }
                return Propagation::Stop;
            }
            Event::Drop(drag) => {
                let from = drag.data.take::<Item>().unwrap().0;
                seen.push(format!("drop {from} on {}", self.line.unwrap()));
            }
            Event::DragLeave => seen.push("leave".into()),
            Event::DragEnd { effect } => seen.push(format!("end {}", effect.is_some())),
            _ => {}
        }
        Propagation::Continue
    }
}

struct RowsView(Log<String>);

impl View for RowsView {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let rows = Rows {
            seen: self.0,
            line: None,
        };
        tree.insert_widget(rows, Default::default())
    }
}

#[test]
fn a_widget_drags_its_own_rows_and_can_refuse_a_drop() {
    let seen = log::<String>();
    let mut ui = TestHarness::new(vstack((RowsView(seen.clone()),)));
    ui.drag(Point::new(50.0, 15.0), Point::new(50.0, 45.0));
    assert_eq!(
        *seen.borrow(),
        ["start", "drop 0 on 1", "leave", "end true"]
    );
    seen.borrow_mut().clear();
    ui.drag(Point::new(50.0, 15.0), Point::new(50.0, 75.0));
    assert_eq!(seen.borrow().last().unwrap(), "end false");
    assert!(!seen.borrow().iter().any(|s| s.starts_with("drop")));
}

#[test]
fn an_announcement_is_a_polite_live_region_that_repeats() {
    let view = button("move").on_click_with(|cx| cx.announce("Moved to 2 of 5"));
    let mut ui = TestHarness::new(view);
    ui.button("move").click();
    let first = ui.by_text("Moved to 2 of 5").resolve();
    assert_eq!(first.node.live(), Some(sagui_core::accesskit::Live::Polite));
    ui.button("move").click();
    let second = ui.by_text("Moved to 2 of 5").resolve();
    assert_ne!(first.id, second.id, "a new node is said again");
    ui.assert_accessible();
}

fn paths(names: &[&str]) -> Vec<PathBuf> {
    names.iter().map(PathBuf::from).collect()
}

#[test]
fn a_drop_zone_takes_all_the_files_of_a_drop_in_one_call() {
    let calls = log::<(Vec<PathBuf>, DropInfo)>();
    let over = signal(false);
    let c = calls.clone();
    let view = vstack((
        label("outside").height(40.0),
        drop_zone(label("zone").height(80.0))
            .accept_extensions(["png", ".TXT"])
            .on_files(move |files, info| c.borrow_mut().push((where_from(&files), info)))
            .on_drag_over(move |v| over.set(v)),
    ));
    let mut ui = TestHarness::new(view);
    let zone = ui.by_text("zone").resolve().bounds;
    let at = zone.origin() + (10.0, 5.0);
    let outside = ui.by_text("outside").center();

    ui.hover_files(at, ["a.PNG", "b.zip"]);
    assert!(over.get());
    ui.hover_files(outside, ["a.PNG", "b.zip"]);
    assert!(!over.get());
    ui.hover_files(at, ["b.zip"]);
    assert!(!over.get(), "nothing it takes");
    ui.hover_files(at, ["a.PNG"]);
    ui.cancel_files();
    assert!(!over.get());

    ui.drop_files(at, ["a.PNG", "b.zip", "c.txt"]);
    ui.drop_files(outside, ["a.png"]);
    let calls = calls.borrow();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, paths(&["a.PNG", "c.txt"]));
    assert_eq!(calls[0].1.position, Point::new(10.0, 5.0));
    assert!(!over.get());
}

fn where_from(files: &[PickedFile]) -> Vec<PathBuf> {
    files.iter().map(|f| f.path().unwrap().to_owned()).collect()
}

#[test]
fn a_dropped_file_without_a_path_can_be_read() {
    let seen = log::<(String, Vec<u8>)>();
    let c = seen.clone();
    let view = drop_zone(label("zone").height(80.0))
        .accept_extensions(["csv"])
        .on_files(move |files, _| {
            let read = |file: &PickedFile| (file.name().to_owned(), file.read().unwrap());
            c.borrow_mut().extend(files.iter().map(read));
        });
    let mut ui = TestHarness::new(view);
    let at = ui.by_text("zone").center();
    let made = |name| PickedFile::from_bytes(name, "", *b"1;2");
    ui.drop_files(at, [made("a.csv"), made("b.txt")]);
    assert_eq!(*seen.borrow(), [("a.csv".to_owned(), b"1;2".to_vec())]);
}

/// A root widget written for 0.4 still hears of files nothing else took.
struct Root(Log<PathBuf>);

impl Widget for Root {
    fn measure(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], c: BoxConstraints) -> Size {
        c.constrain(Size::new(100.0, 100.0))
    }
    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}
    fn event(&mut self, _: &mut Cx<'_>, event: &Event, _: Rect, _: NodeFlags) -> Propagation {
        if let Event::FileDropped(path) = event {
            self.0.borrow_mut().push(path.clone());
        }
        Propagation::Continue
    }
}

struct RootView(Log<PathBuf>);

impl View for RootView {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(Root(self.0), Default::default())
    }
}

#[test]
fn files_nothing_takes_reach_the_root_one_by_one() {
    let seen = log::<PathBuf>();
    let mut ui = TestHarness::new(RootView(seen.clone()));
    ui.drop_files(Point::new(5.0, 5.0), ["a", "b"]);
    assert_eq!(*seen.borrow(), paths(&["a", "b"]));
}

#[test]
fn files_a_host_reports_one_by_one_arrive_together() {
    let calls = log::<Vec<PathBuf>>();
    let c = calls.clone();
    let view = drop_zone(label("zone").height(80.0))
        .on_files(move |files, _| c.borrow_mut().push(where_from(&files)));
    let mut ui = TestHarness::new(view);
    let at = ui.by_text("zone").center();
    let tree = &mut ui.tree;
    for name in ["a", "b"] {
        tree.file_hovered(name.into());
    }
    assert!(tree.files_waiting());
    assert!(tree.deliver_files(at), "still hovering");
    for name in ["a", "b"] {
        tree.file_dropped(name.into());
    }
    assert!(!tree.deliver_files(at));
    assert!(!tree.files_waiting());
    assert_eq!(*calls.borrow(), [paths(&["a", "b"])]);
}

#[test]
fn without_a_drop_target_a_reported_file_goes_straight_to_the_root() {
    let seen = log::<PathBuf>();
    let mut ui = TestHarness::new(RootView(seen.clone()));
    let tree = &mut ui.tree;
    tree.file_hovered("a".into());
    assert!(!tree.files_waiting(), "nothing to gather for");
    tree.file_dropped("a".into());
    assert_eq!(*seen.borrow(), paths(&["a"]));
}
