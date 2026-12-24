//! `ScrollHandle`: read, set and keep the position of a scroll view.
#![cfg(feature = "headless")]
use sagui::core::tree::{NodeFlags, TreeLayoutCx, UiTree, Widget};
use sagui::core::{geometry::BoxConstraints, render::PaintCx};
use sagui::headless::TestApp;
use sagui::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

fn app<V: View + 'static>(f: impl FnOnce() -> V + 'static) -> TestApp {
    TestApp::builder().size(200, 100).mount(f)
}

/// Twenty rows, 20 DIP each: 400 DIP of content.
fn rows() -> impl View {
    for_each((0..20).collect::<Vec<_>>(), |_, i| {
        text(format!("row {i}")).frame_height(20)
    })
    .spacing(0)
}

fn at(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

#[test]
fn requests_made_before_mount_apply_on_the_first_layout() {
    for (make, expected) in [
        (0, at(0., 120.)),
        (1, at(0., 300.)),
        (2, at(0., 0.)),
        (3, at(0., 300.)),
        (4, at(0., 0.)),
    ] {
        let handle = scroll_handle();
        match make {
            0 => handle.set(at(0., 120.)),
            1 => handle.scroll_to_bottom(),
            2 => handle.scroll_to_top(),
            3 => handle.set(at(50., 9000.)),
            _ => handle.set(at(f64::NAN, -20.)),
        }
        let mut ui = app(move || scroll(rows()).scroll_handle(handle));
        ui.run_until_idle();
        assert_eq!(handle.offset(), expected, "case {make}");
        assert_eq!(handle.max_offset(), at(0., 300.));
    }
}

#[test]
fn set_scrolls_the_content_and_offset_follows_the_user() {
    let handle = scroll_handle();
    let mut ui = app(move || scroll(rows()).scroll_handle(handle));
    handle.set(at(0., 100.));
    ui.run_until_idle();
    assert_eq!(ui.by_text("row 5").bounds().y0, 0.);
    ui.wheel_at(at(50., 50.), 0., -1.);
    ui.run_until_idle();
    assert_eq!(handle.offset(), at(0., 136.));
    handle.scroll_to_top();
    ui.run_until_idle();
    assert_eq!(ui.by_text("row 0").bounds().y0, 0.);
    handle.scroll_to_bottom();
    ui.run_until_idle();
    assert_eq!(handle.offset(), at(0., 300.));
}

#[test]
fn a_label_can_read_the_offset() {
    let handle = scroll_handle();
    let mut ui = app(move || {
        col![
            text(move || format!("at {}", handle.offset().y)).frame_size(100, 20),
            scroll(rows()).scroll_handle(handle).flex(1),
        ]
    });
    ui.run_until_idle();
    ui.expect_text("at 0");
    ui.wheel_at(at(50., 50.), 0., -1.);
    ui.run_until_idle();
    ui.expect_text("at 36");
    handle.set(at(0., 75.));
    ui.run_until_idle();
    ui.expect_text("at 75");
}

/// Tall content that counts how often it is measured.
struct Counted(Rc<Cell<u32>>);
impl View for Counted {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(self, Default::default())
    }
}
impl Widget for Counted {
    fn measure(&mut self, _: &mut TreeLayoutCx<'_>, _: &[NodeId], c: BoxConstraints) -> Size {
        self.0.set(self.0.get() + 1);
        c.constrain(Size::new(50., 1000.))
    }
    fn paint(&self, _: &mut PaintCx<'_>, _: Rect, _: NodeFlags) {}
}

#[test]
fn reading_the_offset_does_not_remeasure_the_content_or_keep_redrawing() {
    let handle = scroll_handle();
    let measured = Rc::new(Cell::new(0));
    let content = Counted(measured.clone());
    let mut ui = app(move || {
        col![
            text(move || format!("at {}", handle.offset().y)).frame_size(100, 20),
            scroll(content).scroll_handle(handle).flex(1),
        ]
    });
    ui.run_until_idle();
    let before = measured.get();
    for y in [10., 20., 30.] {
        handle.set(at(0., y));
        ui.run_until_idle();
        ui.wheel_at(at(50., 50.), 0., -1.);
        ui.run_until_idle();
    }
    assert_eq!(measured.get(), before);
    let frames = ui.frames_rendered();
    for _ in 0..5 {
        ui.pump_frame();
    }
    assert_eq!(ui.frames_rendered(), frames);
}

#[test]
fn position_survives_the_view_being_rebuilt() {
    let handle = scroll_handle();
    let shown = signal(true);
    let mut ui = app(move || when(shown, move || scroll(rows()).scroll_handle(handle)));
    handle.scroll_to_bottom();
    ui.run_until_idle();
    // An old request is not replayed over what the user did afterwards.
    ui.wheel_at(at(50., 50.), 0., 1.);
    ui.run_until_idle();
    assert_eq!(handle.offset(), at(0., 264.));
    shown.set(false);
    ui.run_until_idle();
    assert_eq!(handle.offset(), at(0., 264.));
    shown.set(true);
    ui.run_until_idle();
    assert_eq!(handle.offset(), at(0., 264.));
    assert_eq!(ui.by_text("row 14").bounds().y0, 16.);
}

#[test]
fn content_size_changes_clamp_the_position() {
    let handle = scroll_handle();
    let items = signal((0..20).collect::<Vec<_>>());
    let mut ui = app(move || {
        scroll(for_each(items, |_, i| text(format!("row {i}")).frame_height(20)).spacing(0))
            .scroll_handle(handle)
    });
    handle.scroll_to_bottom();
    ui.run_until_idle();
    items.update(|v| v.truncate(8));
    ui.run_until_idle();
    assert_eq!(handle.offset(), at(0., 60.));
    assert_eq!(handle.max_offset(), at(0., 60.));
    items.set((0..30).collect());
    ui.run_until_idle();
    assert_eq!(handle.offset(), at(0., 60.));
    assert_eq!(handle.max_offset(), at(0., 500.));
}

#[test]
fn scroll_to_reveals_a_view() {
    let handle = scroll_handle();
    let target = NodeRef::new();
    let anchor = target.clone();
    let count = signal(20);
    let mut ui = app(move || {
        let anchor = anchor.clone();
        scroll(
            col![
                switch(count, |&n| {
                    for_each((0..n).collect::<Vec<_>>(), |_, i| {
                        text(format!("row {i}")).frame_height(20)
                    })
                    .spacing(0)
                }),
                text("end").frame_height(20).bind_ref(anchor),
                text("tail").frame_height(200),
            ]
            .gap(0),
        )
        .scroll_handle(handle)
    });
    handle.scroll_to(&target);
    ui.run_until_idle();
    assert_eq!(ui.by_text("end").bounds().y1, 100.);
    // Above the viewport it lines up with the top.
    handle.scroll_to_bottom();
    ui.run_until_idle();
    handle.scroll_to(&target);
    ui.run_until_idle();
    assert_eq!(ui.by_text("end").bounds().y0, 0.);
    // Asked together with the change that moves it.
    count.set(40);
    handle.scroll_to(&target);
    ui.run_until_idle();
    assert_eq!(ui.by_text("end").bounds().y1, 100.);
}

#[test]
fn a_view_that_is_not_there_yet_is_revealed_when_it_appears() {
    let handle = scroll_handle();
    let target = NodeRef::new();
    let anchor = target.clone();
    let shown = signal(false);
    let mut ui = app(move || {
        scroll(col![
            rows(),
            when(shown, move || {
                text("late").frame_height(20).bind_ref(anchor.clone())
            }),
        ])
        .scroll_handle(handle)
    });
    handle.scroll_to(&target);
    ui.run_until_idle();
    assert_eq!(handle.offset(), at(0., 0.));
    shown.set(true);
    ui.run_until_idle();
    assert_eq!(ui.by_text("late").bounds().y1, 100.);
}

#[test]
fn horizontal_both_axes_and_fractional_scale() {
    let across = scroll_handle();
    let both = scroll_handle();
    let mut ui = TestApp::builder()
        .size(200, 200)
        .scale(1.25)
        .mount(move || {
            col![
                scroll(text("wide").frame_size(600, 20))
                    .horizontal()
                    .scroll_handle(across)
                    .frame_height(40),
                scroll(text("big").frame_size(500, 400))
                    .both_axes()
                    .scroll_handle(both)
                    .frame_height(100),
            ]
            .gap(0)
        });
    across.set(at(33.3, 50.));
    both.set(at(33.3, 33.3));
    ui.run_until_idle();
    // Whole device pixels: 42 / 1.25.
    assert_eq!(across.offset(), at(33.6, 0.));
    assert_eq!(both.offset(), at(33.6, 33.6));
    across.scroll_to_bottom();
    both.set(at(f64::INFINITY, f64::INFINITY));
    ui.run_until_idle();
    assert_eq!(across.offset(), at(33.6, 0.));
    assert_eq!(across.max_offset(), at(400., 0.));
    // Each bar takes 10, so the end is that much further.
    assert_eq!(both.offset(), at(310., 310.));
}

#[test]
fn nested_views_have_their_own_positions() {
    let outer = scroll_handle();
    let inner = scroll_handle();
    let target = NodeRef::new();
    let anchor = target.clone();
    let mut ui = app(move || {
        scroll(
            col![
                text("head").frame_height(60),
                scroll(col![rows(), text("deep").frame_height(20).bind_ref(anchor)])
                    .scroll_handle(inner)
                    .frame_height(80),
                text("foot").frame_height(200),
            ]
            .gap(0),
        )
        .scroll_handle(outer)
    });
    inner.scroll_to(&target);
    ui.run_until_idle();
    assert_eq!(outer.offset(), at(0., 0.));
    assert_eq!(inner.offset(), inner.max_offset());
    outer.scroll_to(&target);
    ui.run_until_idle();
    assert_eq!(ui.by_text("deep").bounds().y1, 100.);
}

#[test]
fn one_handle_on_two_views() {
    let handle = scroll_handle();
    let mut ui = app(move || {
        row![
            scroll(rows()).scroll_handle(handle).flex(1),
            scroll(col![rows(), rows()]).scroll_handle(handle).flex(1),
        ]
        .gap(0)
        .fill_width()
    });
    // A request moves both, each within its own range.
    handle.set(at(0., 100.));
    ui.run_until_idle();
    // The user moves one view only, and the handle reports it without a fight.
    ui.wheel_at(at(150., 50.), 0., -10.);
    ui.run_until_idle();
    assert_eq!(handle.offset(), at(0., 460.));
}

#[test]
fn scrolling_by_hand_cancels_a_waiting_request() {
    let handle = scroll_handle();
    let target = NodeRef::new();
    let anchor = target.clone();
    let shown = signal(false);
    let mut ui = app(move || {
        scroll(col![
            rows(),
            when(shown, move || {
                text("late").frame_height(20).bind_ref(anchor.clone())
            }),
        ])
        .scroll_handle(handle)
    });
    handle.scroll_to(&target);
    ui.run_until_idle();
    ui.wheel_at(at(50., 50.), 0., -1.);
    shown.set(true);
    ui.run_until_idle();
    assert_eq!(handle.offset(), at(0., 36.));
}

#[test]
fn the_scrollbar_follows_a_request() {
    let handle = scroll_handle();
    let mut ui = app(move || scroll(rows()).scroll_handle(handle));
    // The thumb is the only rounded rectangle here.
    let thumb = |ui: &TestApp| {
        ui.commands().iter().find_map(|c| match c {
            sagui::core::render::RenderCommand::FillRoundedRect { rect, .. } => {
                Some(rect.rect().y0)
            }
            _ => None,
        })
    };
    let top = thumb(&ui);
    handle.scroll_to_bottom();
    ui.run_until_idle();
    assert!(thumb(&ui) > top);
}

#[test]
fn the_example_in_the_layout_contract() {
    let log = scroll_handle();
    let mut ui = app(move || {
        col![
            text(move || format!("{} of {}", log.offset().y, log.max_offset().y)),
            button("Latest").on_click(move || log.scroll_to_bottom()),
            scroll(rows()).scroll_handle(log).flex(1),
        ]
    });
    ui.button("Latest").click();
    ui.run_until_idle();
    assert_eq!(log.offset(), log.max_offset());
}

/// A horizontal view over 600 DIP of content in a 200 by 100 window.
fn sideways(handle: ScrollHandle) -> impl View {
    scroll(text("wide").frame_size(600, 40))
        .horizontal()
        .scroll_handle(handle)
}

#[test]
fn the_horizontal_scrollbar_can_be_dragged() {
    let handle = scroll_handle();
    let mut ui = app(move || sideways(handle).frame_height(100));
    let thumb = |ui: &TestApp| {
        ui.commands().iter().find_map(|c| match c {
            sagui::core::render::RenderCommand::FillRoundedRect { rect, .. } => Some(rect.rect()),
            _ => None,
        })
    };
    let rest = thumb(&ui).expect("a thumb");
    let grab = rest.center();
    ui.move_to(grab);
    assert!(thumb(&ui).unwrap().height() > rest.height(), "hover");
    ui.drag(grab, at(grab.x + 20., grab.y));
    ui.run_until_idle();
    assert!(handle.offset().x > 40., "{:?}", handle.offset());
    // A release ends the drag.
    let dropped = handle.offset();
    ui.move_to(at(10., grab.y));
    ui.run_until_idle();
    assert_eq!(handle.offset(), dropped);
    // A press on the track jumps there.
    ui.click_at(at(195., grab.y));
    ui.run_until_idle();
    assert_eq!(handle.offset(), handle.max_offset());
}

#[test]
fn a_finger_can_drag_the_horizontal_thumb() {
    use sagui::core::touch::TouchPhase;
    let handle = scroll_handle();
    let mut ui = app(move || sideways(handle).frame_height(100));
    ui.touch(TouchPhase::Started, 1, at(20., 94.));
    ui.touch(TouchPhase::Moved, 1, at(40., 94.));
    ui.touch(TouchPhase::Moved, 1, at(60., 94.));
    ui.touch(TouchPhase::Ended, 1, at(60., 94.));
    ui.run_until_idle();
    // The thumb moved right, so the content went forward; panning would go back.
    assert!(handle.offset().x > 40., "{:?}", handle.offset());
}

#[test]
fn both_scrollbars_are_usable() {
    let handle = scroll_handle();
    let mut ui = app(move || {
        scroll(text("big").frame_size(600, 400))
            .both_axes()
            .scroll_handle(handle)
    });
    // Each track stops short of the corner the other one uses. The content ends
    // before the bars, so it scrolls 10 further than without them.
    ui.click_at(at(185., 94.));
    ui.run_until_idle();
    assert_eq!(handle.offset(), at(410., 0.));
    ui.click_at(at(194., 85.));
    ui.run_until_idle();
    assert_eq!(handle.offset(), at(410., 310.));
}

#[test]
fn a_position_survives_content_that_is_built_during_layout() {
    let handle = scroll_handle();
    let shown = signal(true);
    let mut ui = app(move || {
        when(shown, move || {
            scroll(breakpoints(|| text("wide").frame_size(600, 40)))
                .horizontal()
                .scroll_handle(handle)
        })
    });
    handle.set(at(150., 0.));
    ui.run_until_idle();
    assert_eq!(handle.offset(), at(150., 0.));
    for state in [false, true] {
        shown.set(state);
        ui.run_until_idle();
    }
    assert_eq!(handle.offset(), at(150., 0.));
}
