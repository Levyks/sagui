//! Short transitions: what moves, what jumps, and that a window at rest does
//! nothing.
#![cfg(feature = "headless")]

use sagui::core::geometry::BoxConstraints;
use sagui::core::render::{RenderCommand, RenderList};
use sagui::core::tree::{ChildClip, NodeFlags, TreeLayoutCx, UiTree, Widget};
use sagui::core::{id::NodeId, render::PaintCx};
use sagui::headless::TestApp;
use sagui::prelude::*;
use std::time::Duration;

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn moving<V: View + 'static>(theme: Theme, view: impl FnOnce() -> V) -> TestApp {
    TestApp::builder()
        .size(400, 200)
        .theme(theme)
        .reduced_motion(false)
        .mount(view)
}

/// The first rounded fill that covers `at`.
fn fill_at(ui: &TestApp, at: Point) -> Color {
    ui.commands()
        .iter()
        .find_map(|c| match c {
            RenderCommand::FillRoundedRect { rect, brush } if rect.rect().contains(at) => {
                Some(brush.primary_color())
            }
            _ => None,
        })
        .expect("no fill there")
}

/// Where the thumb of the one switch is.
fn thumb(ui: &TestApp) -> f64 {
    ui.commands()
        .iter()
        .find_map(|c| match c {
            RenderCommand::FillCircle { center, .. } => Some(center.x),
            _ => None,
        })
        .expect("no thumb")
}

/// The left end of the two DIP line under the chosen tab.
fn underline(ui: &TestApp) -> f64 {
    let accent = Theme::indigo().colors.accent;
    ui.commands()
        .iter()
        .find_map(|c| match c {
            RenderCommand::FillRect { rect, brush }
                if rect.height() == 2.0 && brush.primary_color() == accent =>
            {
                Some(rect.x0)
            }
            _ => None,
        })
        .expect("no underline")
}

#[test]
fn hover_appears_at_once_and_fades_away() {
    let theme = Theme::indigo();
    let mut ui = moving(theme, || vstack((button("Go"),)));
    let at = ui.button("Go").bounds().center();
    let rest = fill_at(&ui, at);
    ui.move_to(at);
    assert_eq!(fill_at(&ui, at), theme.colors.hover);
    assert!(!ui.is_animating());

    ui.move_to(Point::new(390.0, 190.0));
    assert_eq!(fill_at(&ui, at), theme.colors.hover, "starts where it was");
    ui.advance_time(ms(40));
    let half = fill_at(&ui, at);
    assert!(half != rest && half != theme.colors.hover, "{half:?}");
    assert!(ui.is_animating());
    ui.advance_time(ms(80));
    assert_eq!(fill_at(&ui, at), rest);
    assert!(!ui.is_animating());
}

#[test]
fn a_press_fades_back_to_the_hover_look() {
    let theme = Theme::indigo();
    let mut ui = moving(theme, || vstack((button("Go"),)));
    let at = ui.button("Go").bounds().center();
    ui.press_at(at);
    assert_eq!(fill_at(&ui, at), theme.colors.pressed);
    ui.release_at(at);
    ui.advance_time(ms(40));
    let half = fill_at(&ui, at);
    assert!(
        half != theme.colors.pressed && half != theme.colors.hover,
        "{half:?}"
    );
    ui.advance_time(ms(80));
    assert_eq!(fill_at(&ui, at), theme.colors.hover);
}

#[test]
fn a_switch_thumb_slides_and_turns_back_from_where_it_is() {
    let on = signal(false);
    let mut ui = moving(Theme::indigo(), move || toggle_switch("Wifi", on));
    let off_x = thumb(&ui);
    on.set(true);
    ui.pump_frame();
    assert_eq!(thumb(&ui), off_x);
    ui.advance_time(ms(60));
    let mid = thumb(&ui);
    assert!(mid > off_x + 2.0, "{off_x} {mid}");
    on.set(false);
    ui.pump_frame();
    assert_eq!(thumb(&ui), mid, "no jump when interrupted");
    ui.advance_time(ms(40));
    assert!(thumb(&ui) < mid && thumb(&ui) > off_x);
    ui.advance_time(ms(200));
    assert_eq!(thumb(&ui), off_x);
    assert!(!ui.is_animating());
}

#[test]
fn the_tab_underline_slides_to_the_chosen_tab() {
    let page = signal(0usize);
    let mut ui = moving(Theme::indigo(), move || {
        tab_control(
            page,
            vec![
                tab_item("First", label("1")),
                tab_item("Second", label("2")),
            ],
        )
    });
    let first = underline(&ui);
    page.set(1);
    ui.pump_frame();
    assert_eq!(underline(&ui), first);
    ui.advance_time(ms(60));
    let mid = underline(&ui);
    ui.advance_time(ms(200));
    let second = underline(&ui);
    assert!(first < mid && mid < second, "{first} {mid} {second}");
}

#[test]
fn the_raised_segment_slides_to_the_chosen_one() {
    let theme = Theme::indigo();
    let value = signal(0usize);
    let mut ui = moving(theme, move || segmented([0usize, 1], value));
    // The piece is the second fill: the track is the first.
    let piece = |ui: &TestApp| {
        ui.commands()
            .iter()
            .filter_map(|c| match c {
                RenderCommand::FillRoundedRect { rect, .. } => Some(rect.rect().x0),
                _ => None,
            })
            .nth(1)
            .expect("no piece")
    };
    let first = piece(&ui);
    value.set(1);
    ui.pump_frame();
    assert_eq!(piece(&ui), first);
    ui.advance_time(ms(60));
    let mid = piece(&ui);
    ui.advance_time(ms(200));
    assert!(first < mid && mid < piece(&ui), "{first} {mid}");
}

#[test]
fn with_reduced_motion_everything_jumps() {
    let on = signal(false);
    // Headless tests run this way unless they ask otherwise.
    let mut ui = TestApp::builder()
        .size(400, 200)
        .mount(move || vstack((toggle_switch("Wifi", on), button("Go"))));
    let at = ui.button("Go").bounds().center();
    let rest = fill_at(&ui, at);
    ui.move_to(at);
    ui.move_to(Point::new(390.0, 190.0));
    assert_eq!(fill_at(&ui, at), rest);
    let off_x = thumb(&ui);
    on.set(true);
    ui.pump_frame();
    assert!(thumb(&ui) > off_x + 10.0);
    assert!(!ui.is_animating());
}

/// Draws the frames a window would, 8 ms apart, and returns how many.
fn run_window(tree: &mut UiTree, list: &mut RenderList, now: &mut Duration) -> usize {
    let mut frames = 0;
    while tree.needs_redraw() || tree.is_animating() {
        *now += ms(8);
        tree.tick_animations(*now);
        tree.layout(Size::new(300.0, 100.0));
        tree.paint(list);
        frames += 1;
        assert!(frames < 100, "never comes to rest");
    }
    frames
}

#[test]
fn a_window_at_rest_asks_for_no_frame_and_no_timer() {
    let mut tree = UiTree::new();
    let root = tree.mount(|tree| hstack((button("One"), button("Two"))).build(tree));
    tree.set_root(root);
    let (mut list, mut now) = (RenderList::new(), Duration::ZERO);
    run_window(&mut tree, &mut list, &mut now);
    assert_eq!(run_window(&mut tree, &mut list, &mut now), 0);

    let move_to = |tree: &mut UiTree, x, y| {
        tree.dispatch_event(&sagui::core::event::Event::PointerMove {
            pos: Point::new(x, y),
            modifiers: Modifiers::empty(),
        });
    };
    move_to(&mut tree, 10.0, 10.0);
    assert_eq!(
        run_window(&mut tree, &mut list, &mut now),
        1,
        "hover is instant"
    );
    move_to(&mut tree, 290.0, 90.0);
    let frames = run_window(&mut tree, &mut list, &mut now);
    assert!((5..=20).contains(&frames), "a 100 ms fade took {frames}");
    assert!(!tree.is_animating() && !tree.needs_redraw());
    assert_eq!(tree.tick_timers(now), None);
}

#[test]
fn a_widget_removed_while_moving_leaves_nothing_running() {
    let shown = signal(true);
    let mut ui = moving(Theme::indigo(), move || {
        switch(
            move || shown.get(),
            |&shown| {
                if shown {
                    vstack((button("Go"),)).boxed()
                } else {
                    label("gone").boxed()
                }
            },
        )
    });
    let at = ui.button("Go").bounds().center();
    ui.move_to(at);
    ui.move_to(Point::new(390.0, 190.0));
    assert!(ui.is_animating());
    shown.set(false);
    ui.pump_frame();
    assert!(!ui.is_animating());
}

/// Every fill, stroke and circle colour in the frame.
fn colors(ui: &TestApp) -> Vec<Color> {
    ui.commands()
        .iter()
        .filter_map(|c| match c {
            RenderCommand::FillRoundedRect { brush, .. } => Some(brush.primary_color()),
            RenderCommand::FillCircle { color, .. } => Some(*color),
            _ => None,
        })
        .collect()
}

/// Hovers `at`, leaves, and checks that the look is on its way out and then gone.
#[track_caller]
fn fades(ui: &mut TestApp, at: Point) {
    let rest = colors(ui);
    ui.move_to(at);
    let lit = colors(ui);
    assert_ne!(lit, rest, "no hover look");
    ui.move_to(Point::new(390.0, 190.0));
    ui.advance_time(ms(40));
    let half = colors(ui);
    assert!(half != rest && half != lit, "did not fade");
    ui.advance_time(ms(120));
    assert_eq!(colors(ui), rest);
    assert!(!ui.is_animating());
}

fn near_left<V: View + 'static>(view: impl FnOnce() -> V) -> (TestApp, Point) {
    let ui = moving(Theme::indigo(), move || vstack((view(),)));
    (ui, Point::new(8.0, 12.0))
}

#[test]
fn checkbox_radio_and_radio_group_hover_fades_away() {
    let (mut ui, at) = near_left(|| checkbox("Wifi", signal(false)));
    fades(&mut ui, at);
    let (mut ui, at) = near_left(|| radio_button("Wifi", 1, signal(0)));
    fades(&mut ui, at);
    let (mut ui, at) = near_left(|| radio_group([1, 2], signal(0)));
    fades(&mut ui, at);
}

#[test]
fn slider_thumb_hover_fades_away() {
    let (mut ui, _) = near_left(|| slider(signal(0.5), 0.0, 1.0).width(200.0));
    let thumb = ui
        .commands()
        .iter()
        .find_map(|c| match c {
            RenderCommand::FillCircle { center, .. } => Some(*center),
            _ => None,
        })
        .expect("no thumb");
    fades(&mut ui, thumb);
}

#[test]
fn both_halves_of_a_split_button_fade_away() {
    for x in [8.0, -8.0] {
        let (mut ui, _) = near_left(|| split_button("Save", |_| {}, Vec::new()));
        let bounds = ui.button("Save").bounds();
        let x = if x > 0.0 {
            bounds.x0 + x
        } else {
            bounds.x1 + x
        };
        fades(&mut ui, Point::new(x, bounds.center().y));
    }
}

/// A tall block that counts how often it is measured.
struct Tall(std::rc::Rc<std::cell::Cell<usize>>);

impl Widget for Tall {
    fn measure(
        &mut self,
        _cx: &mut TreeLayoutCx<'_>,
        _children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        self.0.set(self.0.get() + 1);
        constraints.constrain(Size::new(100.0, 80.0))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
        cx.fill_rect(bounds, Color::rgb(1, 2, 3));
    }
}

impl View for Tall {
    fn build(self, tree: &mut UiTree) -> NodeId {
        tree.insert_widget(self, Default::default())
    }
}

struct Opening {
    ui: TestApp,
    open: RwSignal<bool>,
    measured: std::rc::Rc<std::cell::Cell<usize>>,
}

fn opening(reduced: bool) -> Opening {
    let open = signal(false);
    let measured = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = measured.clone();
    let ui = TestApp::builder()
        .size(400, 300)
        .reduced_motion(reduced)
        .mount(move || vstack((expander("More", open, Tall(count)), button("Below"))));
    Opening { ui, open, measured }
}

/// The top of the button under the expander.
fn below(ui: &mut TestApp) -> f64 {
    ui.button("Below").bounds().y0
}

#[test]
fn an_expander_opens_and_closes_by_moving_what_is_under_it() {
    let Opening {
        mut ui,
        open,
        measured,
    } = opening(false);
    let closed = below(&mut ui);
    assert!(!ui.is_animating(), "first appearance");

    open.set(true);
    ui.pump_frame();
    assert_eq!(below(&mut ui), closed, "starts where it was");
    ui.advance_time(ms(60));
    let mid = below(&mut ui);
    assert!(mid > closed + 10.0, "{closed} {mid}");
    // The content is at full size, and cut off where the expander ends.
    let block = |ui: &TestApp| {
        let mut clip = None;
        for c in ui.commands() {
            match c {
                RenderCommand::PushClip(r) => clip = Some(*r),
                RenderCommand::FillRect { rect, brush }
                    if brush.primary_color() == Color::rgb(1, 2, 3) =>
                {
                    return Some((*rect, clip.expect("no clip")));
                }
                _ => {}
            }
        }
        None
    };
    let (rect, clip) = block(&ui).expect("no content");
    assert_eq!(rect.height(), 80.0);
    assert!(clip.y1 < rect.y1, "{clip:?} {rect:?}");
    ui.advance_time(ms(200));
    let full = below(&mut ui);
    assert!(full > mid && !ui.is_animating(), "{mid} {full}");
    assert_eq!(measured.get(), 1, "measured again on a later frame");

    open.set(false);
    ui.pump_frame();
    assert_eq!(below(&mut ui), full);
    ui.advance_time(ms(60));
    let closing = below(&mut ui);
    assert!(closing < full && closing > closed, "{closing}");
    assert!(block(&ui).is_some(), "what closes is still drawn");
    // Turned round in the middle, it carries on from there.
    open.set(true);
    ui.pump_frame();
    assert_eq!(below(&mut ui), closing);
    open.set(false);
    ui.pump_frame();
    ui.advance_time(ms(200));
    assert_eq!(below(&mut ui), closed);
    assert!(block(&ui).is_none() && !ui.is_animating());
    assert_eq!(measured.get(), 1);
}

#[test]
fn closing_content_is_out_of_reach_at_once() {
    let open = signal(true);
    let mut ui = TestApp::builder()
        .size(400, 300)
        .reduced_motion(false)
        .mount(move || vstack((expander("More", open, button("Inside")), button("Below"))));
    let inside = ui.button("Inside").bounds().center();
    open.set(false);
    ui.pump_frame();
    assert!(ui.is_animating());
    let labels: Vec<_> = ui
        .accessibility_tree()
        .nodes
        .iter()
        .filter_map(|(_, n)| n.label().map(str::to_owned))
        .collect();
    assert!(!labels.iter().any(|l| l == "Inside"), "{labels:?}");
    ui.press_key(Key::Tab, Modifiers::empty());
    ui.press_key(Key::Tab, Modifiers::empty());
    let rest = fill_at(&ui, inside);
    ui.move_to(inside);
    assert_eq!(fill_at(&ui, inside), rest, "it still answers the pointer");
}

#[test]
fn an_expander_jumps_with_reduced_motion_and_under_held_keys() {
    let Opening { mut ui, open, .. } = opening(true);
    let closed = below(&mut ui);
    open.set(true);
    ui.pump_frame();
    assert!(below(&mut ui) > closed + 80.0 && !ui.is_animating());

    let Opening { mut ui, open, .. } = opening(false);
    let closed = below(&mut ui);
    ui.press_key(Key::Tab, Modifiers::empty());
    ui.press_key(Key::Enter, Modifiers::empty());
    assert!(open.get() && ui.is_animating());
    ui.press_key(Key::Enter, Modifiers::empty());
    assert!(!open.get());
    assert_eq!(below(&mut ui), closed, "a second press jumps");
    ui.advance_time(ms(8));
    assert!(!ui.is_animating());
}

#[test]
fn the_navigation_pane_slides_open_and_shut() {
    let mut ui = moving(Theme::indigo(), || {
        navigation_view(signal(0), vec![nav_item("Home", button("Page"))])
    });
    let page = |ui: &mut TestApp| ui.button("Page").bounds();
    let wide = page(&mut ui);
    let toggle = Point::new(20.0, 20.0);
    ui.click_at(toggle);
    assert_eq!(page(&mut ui).x0, wide.x0, "starts where it was");
    let width = page(&mut ui).width();
    assert!(width > wide.width(), "laid out once, at the final width");
    ui.advance_time(ms(60));
    let mid = page(&mut ui);
    assert!(mid.x0 < wide.x0 && mid.width() == width, "{mid:?}");
    ui.advance_time(ms(200));
    let narrow = page(&mut ui).x0;
    assert!(narrow < mid.x0 && !ui.is_animating(), "{narrow} {mid:?}");
    ui.click_at(toggle);
    ui.advance_time(ms(200));
    assert_eq!(page(&mut ui), wide);
}

/// Three rows of 30 DIPs as child views, the second of them opening.
struct Rows(std::rc::Rc<RowReveal>);

impl Widget for Rows {
    fn measure(
        &mut self,
        cx: &mut TreeLayoutCx<'_>,
        children: &[NodeId],
        constraints: BoxConstraints,
    ) -> Size {
        for &child in children {
            cx.measure_child(child, BoxConstraints::loose(Size::new(200.0, 30.0)));
        }
        constraints.constrain(Size::new(200.0, 90.0))
    }

    fn arrange(&mut self, cx: &mut TreeLayoutCx<'_>, children: &[NodeId], bounds: Rect) {
        for (i, &child) in children.iter().enumerate() {
            let y = bounds.y0 + 30.0 * i as f64;
            cx.arrange_child(child, Rect::new(bounds.x0, y, bounds.x0 + 200.0, y + 30.0));
        }
    }

    fn child_clip(&self, bounds: Rect, index: usize) -> Option<ChildClip> {
        let reveal = self.0.painted()?;
        (index >= reveal.first).then(|| {
            let top = bounds.y0 + 30.0 * reveal.first as f64;
            ChildClip::rect(Rect::new(bounds.x0, top, bounds.x1, bounds.y1))
        })
    }

    fn child_paint_offset(&self, index: usize) -> f64 {
        self.0.painted().map_or(0.0, |reveal| reveal.offset(index))
    }

    fn paint(&self, cx: &mut PaintCx<'_>, _bounds: Rect, _state: NodeFlags) {
        if self.0.frame(cx).is_some() {
            cx.move_children();
        }
    }
}

struct RowsView(std::rc::Rc<RowReveal>);

impl View for RowsView {
    fn build(self, tree: &mut UiTree) -> NodeId {
        let rows = ["One", "Two", "Three"].map(|name| button(name).build(tree));
        tree.insert_widget(Rows(self.0), rows.into_iter().collect())
    }
}

#[test]
fn rows_are_drawn_on_their_way_and_answer_where_they_will_be() {
    let reveal = std::rc::Rc::new(RowReveal::default());
    reveal.open(1, 1, 30.0, 90.0);
    let shared = reveal.clone();
    let mut ui = moving(Theme::indigo(), move || RowsView(shared));
    let drawn = |ui: &TestApp, name: &str| {
        ui.commands()
            .iter()
            .find_map(|c| match c {
                RenderCommand::DrawText { text, origin, .. } if text == name => Some(origin.y),
                _ => None,
            })
            .expect("not drawn")
    };
    let start = [drawn(&ui, "Two"), drawn(&ui, "Three")];
    assert_eq!(ui.button("Three").bounds().y0, 60.0, "laid out as it ends");
    ui.advance_time(ms(60));
    let mid = drawn(&ui, "Three");
    assert!(mid > start[1] && ui.is_animating());
    ui.advance_time(ms(200));
    assert_eq!(drawn(&ui, "Two"), start[0] + 30.0);
    assert_eq!(drawn(&ui, "Three"), start[1] + 30.0);
    assert!(!ui.is_animating() && !reveal.is_running());
}

#[test]
fn a_press_while_the_pane_slides_lands_on_what_is_under_the_pointer() {
    let pressed = signal(0);
    let mut ui = moving(Theme::indigo(), move || {
        navigation_view(
            signal(0),
            vec![nav_item(
                "Home",
                vstack((button("Page").on_click(move || pressed.update(|n| *n += 1)),)),
            )],
        )
    });
    let wide = ui.button("Page").bounds();
    ui.click_at(Point::new(20.0, 20.0));
    ui.advance_time(ms(60));
    let drawn = ui.button("Page").bounds();
    assert!(drawn.x0 < wide.x0 && ui.is_animating());
    // Just inside its left edge as it is now, well left of where it started.
    let at = Point::new(drawn.x0 + 4.0, drawn.center().y);
    assert!(at.x < wide.x0, "{drawn:?} {wide:?}");
    ui.click_at(at);
    assert_eq!(pressed.get(), 1);
}
