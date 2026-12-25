//! What a widget written outside sagui needs of it: scrolling under a selection
//! drag, measuring while painting, the viewport of a scroll handle, and focus on
//! a widget taller than its scroll view.
#![cfg(feature = "headless")]

use sagui::core::id::NodeId;
use sagui::headless::TestApp;
use sagui::widget_prelude::*;
use std::time::Duration;

/// 100 lines of 20, which notes the lowest a drag got and paints one word
/// against its right edge.
#[derive(Clone, Copy)]
struct Tall {
    reached: RwSignal<f64>,
    scrolls_held: bool,
}

impl View for Tall {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(self, Default::default())
    }
}

impl Widget for Tall {
    fn initial_flags(&self) -> NodeFlags {
        NodeFlags::FOCUSABLE
    }

    fn measure(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], limits: BoxConstraints) -> Size {
        limits.constrain(Size::new(200., 2000.))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _: NodeFlags) {
        let font = FontSpec::default();
        let width = cx.measure_text_styled("right", 14., &font).width;
        let at = Point::new(bounds.x1 - width, bounds.y0);
        cx.draw_text_styled("right", at, 14., font, Color::BLACK);
    }

    fn event(&mut self, cx: &mut Cx<'_>, event: &Event, bounds: Rect, _: NodeFlags) -> Propagation {
        match *event {
            Event::PointerDown { .. } if self.scrolls_held => cx.autoscroll_while_held(),
            Event::DragScroll { pos, .. } => self.reached.set(pos.y - bounds.y0),
            _ => {}
        }
        Propagation::Continue
    }
}

fn app(tall: Tall, handle: ScrollHandle) -> TestApp {
    let mut ui =
        TestApp::new(scroll_viewer(tall).scroll_handle(handle).height(100)).with_size(200., 100.);
    ui.pump_frame();
    ui
}

fn frames(ui: &mut TestApp) {
    for _ in 0..10 {
        ui.advance_time(Duration::from_millis(50));
    }
}

#[test]
fn a_held_press_scrolls_until_released() {
    let handle = scroll_handle();
    let reached = signal(0.);
    let tall = Tall {
        reached,
        scrolls_held: true,
    };
    let mut ui = app(tall, handle);
    ui.press_at(Point::new(50., 50.));
    // Resting, not dragged.
    frames(&mut ui);
    assert_eq!(handle.offset().y, 0.);
    ui.move_to(Point::new(50., 130.));
    frames(&mut ui);
    let far = handle.offset().y;
    assert!(far > 100. && far < 1900., "{far}");
    for _ in 0..6 {
        frames(&mut ui);
    }
    assert_eq!(handle.offset().y, 1900.);
    // The widget was told after the last scroll too.
    assert_eq!(reached.get(), 2030.);
    ui.release_at(Point::new(50., 130.));
    handle.set(Point::new(0., 100.));
    ui.pump_frame();
    frames(&mut ui);
    assert_eq!(handle.offset().y, 100.);
}

#[test]
fn a_press_that_did_not_ask_does_not_scroll() {
    let handle = scroll_handle();
    let tall = Tall {
        reached: signal(0.),
        scrolls_held: false,
    };
    let mut ui = app(tall, handle);
    ui.press_at(Point::new(50., 50.));
    ui.move_to(Point::new(50., 130.));
    frames(&mut ui);
    assert_eq!(handle.offset().y, 0.);
}

#[test]
fn a_handle_knows_its_viewport_and_painting_measures() {
    let handle = scroll_handle();
    let tall = Tall {
        reached: signal(0.),
        scrolls_held: false,
    };
    let ui = app(tall, handle);
    let viewport = handle.viewport();
    assert_eq!(viewport.height, 100.);
    assert!(
        viewport.width > 150. && viewport.width <= 200.,
        "{viewport:?}"
    );
    let run = ui.text_runs().into_iter().find(|r| r.text == "right");
    assert_eq!(run.unwrap().bounds.x1, viewport.width);
}

#[test]
fn tab_to_a_widget_taller_than_its_view_keeps_the_position() {
    let handle = scroll_handle();
    let tall = Tall {
        reached: signal(0.),
        scrolls_held: false,
    };
    let mut ui = app(tall, handle);
    handle.set(Point::new(0., 500.));
    ui.pump_frame();
    ui.press_key(Key::Tab, Modifiers::empty());
    ui.pump_frame();
    assert!(ui.focused().is_some());
    assert_eq!(handle.offset().y, 500.);
}
