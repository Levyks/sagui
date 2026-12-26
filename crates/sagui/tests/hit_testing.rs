//! Paintless structural containers never take input from what is under them,
//! and everything that relies on empty space inside a container keeps working.
#![cfg(feature = "headless")]
use sagui::core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, Widget};
use sagui::core::{event::Event, event::Propagation, geometry::BoxConstraints, render::PaintCx};
use sagui::headless::TestApp;
use sagui::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

fn app<V: View + 'static>(f: impl FnOnce() -> V + 'static) -> TestApp {
    TestApp::builder().size(400, 300).mount(f)
}

/// Puts `over` above a full-size button and reports whether a click got through.
fn click_through<V: View + 'static>(over: impl FnOnce() -> V + 'static) -> bool {
    let n = signal(0);
    let mut ui = app(move || {
        stack![
            button("Go").size(400, 300).on_click(move || n.set(1)),
            over().frame_size(400, 300)
        ]
    });
    ui.click_at(Point::new(300., 200.));
    n.get() == 1
}

#[test]
fn hidden_show_over_a_button() {
    assert!(click_through(|| show(false, text("x"))));
}

#[test]
fn hidden_show_over_a_tree() {
    let checks = signal(CheckSet::default());
    struct Node {
        children: Vec<Node>,
    }
    let nodes = signal(vec![Node {
        children: Vec::new(),
    }]);
    let mut ui = app(move || {
        stack![
            tree(nodes, |_: &Node| "a")
                .children(|n| &n.children)
                .label(|_| "Alpha")
                .checked(checks),
            show(false, text("empty")).size(400, 300)
        ]
    });
    ui.tree_item("Alpha").check();
}

/// A small child, so the clicked point is empty space of its container.
fn x() -> impl View {
    text("x").frame_size(20, 20)
}

#[test]
fn paintless_containers_pass_clicks_through() {
    assert!(click_through(|| show(true, x())), "show");
    assert!(click_through(|| either(true, x(), x())), "either");
    assert!(click_through(|| when(true, x)), "when");
    assert!(click_through(|| switch(true, |_| x())), "switch");
    assert!(click_through(|| for_each(vec![1], |_, _| x())), "for_each");
    assert!(
        click_through(|| transition_content(|| 1, ContentTransitionKind::Fade, |_| x())),
        "transition_content"
    );
    assert!(click_through(|| col![x()]), "col");
    assert!(click_through(|| row![x()]), "row");
    assert!(click_through(|| grid![x()]), "grid");
    assert!(click_through(|| dock![x(), x()]), "dock");
    assert!(click_through(|| wrap_panel((x(),))), "wrap_panel");
    assert!(click_through(|| uniform_grid((x(),))), "uniform_grid");
    assert!(click_through(|| border(x())), "border");
    assert!(
        click_through(|| border(x()).background(Color::TRANSPARENT)),
        "transparent border"
    );
    assert!(
        click_through(|| col![x()].background(Color::TRANSPARENT)),
        "transparent col"
    );
    assert!(
        click_through(|| busy_indicator(false, col![])),
        "idle busy_indicator"
    );
}

#[test]
fn painted_containers_still_block() {
    let red = Color::from_hex(0xFF0000);
    assert!(!click_through(move || col![].background(red)), "col");
    assert!(!click_through(move || grid![].background(red)), "grid");
    assert!(!click_through(move || dock![].background(red)), "dock");
    assert!(
        !click_through(move || wrap_panel((text(""),)).background(red)),
        "wrap_panel"
    );
    assert!(!click_through(|| card(text("x"))), "card");
    assert!(
        !click_through(move || border(text("x")).background(red)),
        "border background"
    );
    assert!(
        !click_through(move || border(text("x")).border_color(red)),
        "border outline"
    );
    assert!(
        !click_through(|| busy_indicator(true, col![])),
        "busy busy_indicator"
    );
}

#[test]
fn a_reactive_background_decides_at_click_time() {
    let color = signal(Color::TRANSPARENT);
    let n = signal(0);
    let mut ui = app(move || {
        stack![
            button("Go")
                .size(400, 300)
                .on_click(move || n.update(|n| *n += 1)),
            col![].background(color).size(400, 300)
        ]
    });
    ui.click_at(Point::new(300., 200.));
    color.set(Color::from_hex(0x00FF00));
    ui.click_at(Point::new(300., 200.));
    assert_eq!(n.get(), 1);
}

// Behaviour that relies on empty space inside a container.

#[test]
fn wheel_and_pan_over_empty_space_scroll_the_viewer() {
    let mut ui = app(|| scroll(col![button("Top"), col![].height(800)]));
    ui.wheel_at(Point::new(200., 100.), 0., -1.);
    let wheeled = ui.button("Top").bounds().y0;
    assert!(wheeled < 0., "wheel");
    use sagui::core::touch::TouchPhase;
    ui.touch(TouchPhase::Started, 1, Point::new(200., 200.));
    ui.touch(TouchPhase::Moved, 1, Point::new(200., 100.));
    ui.touch(TouchPhase::Ended, 1, Point::new(200., 100.));
    ui.pump_frame();
    assert!(ui.button("Top").bounds().y0 < wheeled, "pan");
}

#[test]
fn empty_space_of_a_wrapped_container_reaches_the_wrapper() {
    let mut ui = app(|| {
        context_menu(
            col![text("x")].size(400, 300),
            vec![MenuItem::action("Cut", |_| {})],
        )
    });
    ui.right_click_at(Point::new(300., 200.));
    assert!(ui.has_open_popups(), "context_menu");

    let mut ui =
        app(|| tooltip(col![text("x")].size(400, 300), "Help").delay(std::time::Duration::ZERO));
    ui.move_to(Point::new(300., 200.));
    assert!(ui.has_open_popups(), "tooltip");

    let mut ui = app(|| window_drag_area(row![text("x"), spacer()].size(400, 40)));
    ui.click_at(Point::new(300., 20.));
    assert!(!ui.take_window_commands().is_empty(), "window_drag_area");
}

/// A tree with the pointer resting on empty space of `view`.
fn hovering<V: View>(view: V) -> UiTree {
    let mut tree = UiTree::new();
    let root = tree.mount(|tree| view.build(tree));
    tree.set_root(root);
    tree.layout(Size::new(400., 300.));
    tree.dispatch_event(&Event::PointerMove {
        pos: Point::new(300., 200.),
        modifiers: Modifiers::empty(),
    });
    tree
}

#[test]
fn cursor_and_tooltip_set_on_a_container_cover_its_empty_space() {
    let tree = hovering(col![text("x")].cursor(CursorType::Pointer));
    assert_eq!(tree.active_cursor(), CursorType::Pointer);
    let tree = hovering(col![text("x")].with_tooltip("Help".to_string()));
    assert_eq!(tree.hovered_tooltip(), Some("Help"));
}

/// A third-party style widget that wraps content and reacts to presses.
struct Pad<V>(V, Rc<Cell<u32>>);
struct PadWidget(Rc<Cell<u32>>);
impl<V: View> View for Pad<V> {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let child = self.0.build(tree);
        tree.insert_widget(PadWidget(self.1), [child].into_iter().collect())
    }
}
impl Widget for PadWidget {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }
    fn measure(&mut self, cx: &mut TreeLayoutCx<'_>, c: &[NodeId], b: BoxConstraints) -> Size {
        cx.measure_child(c[0], b)
    }
    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}
    fn event(&mut self, _: &mut Cx<'_>, e: &Event, _: Rect, _: NodeFlags) -> Propagation {
        if matches!(e, Event::PointerDown { .. }) {
            self.0.set(self.0.get() + 1);
        }
        Propagation::Continue
    }
}

#[test]
fn a_custom_widget_still_gets_presses_and_focus_from_its_empty_space() {
    let presses = Rc::new(Cell::new(0));
    let seen = presses.clone();
    let mut ui = app(move || Pad(col![text("x")].size(400, 300), seen));
    ui.click_at(Point::new(300., 200.));
    assert_eq!(presses.get(), 1);
    assert!(ui.focused().is_some());
}

#[test]
fn a_press_on_empty_space_of_a_popup_keeps_it_open() {
    let open = signal(true);
    let mut ui = app(move || popup(open, button("Anchor"), || col![text("in")].size(200, 100)));
    ui.pump_frame();
    assert!(ui.has_open_popups());
    // The anchor fills the window, so the popup sits over its lower part. Press the
    // empty space beside the text.
    let text = ui.by_text("in").bounds();
    ui.click_at(Point::new(150., text.y0 + 50.));
    assert!(ui.has_open_popups());
}

/// Whether anything on screen is filled with the theme's hover colour.
fn lit(ui: &TestApp) -> bool {
    let hover = Theme::default().colors.hover;
    ui.commands().iter().any(|c| {
        matches!(c, sagui::core::render::RenderCommand::FillRoundedRect { brush, .. } if *brush == hover.into())
    })
}

#[test]
fn a_clickable_card_stays_lit_over_what_is_in_it() {
    let shown = signal(true);
    let place = NodeRef::new();
    let inside = place.clone();
    let chart = move || text("chart").size(200, 40).bind_ref(inside.clone());
    let card = metric_card("Servers", "3")
        .chart(when(shown, chart))
        .on_click(|| {});
    let mut ui = app(move || col![card, spacer()].stretch().size(300, 280));
    let chart = ui.bounds_of(place.id().unwrap()).center();
    assert!(!lit(&ui));
    ui.move_to(chart);
    ui.pump_frame();
    assert!(lit(&ui), "over the chart");
    // What is under the pointer goes away: the card is still there.
    shown.set(false);
    ui.pump_frame();
    assert!(lit(&ui), "the chart is gone");
    ui.move_to(Point::new(150., 270.));
    ui.pump_frame();
    assert!(!lit(&ui), "beside the card");
}
