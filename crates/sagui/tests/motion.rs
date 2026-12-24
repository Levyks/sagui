//! Short transitions: what moves, what jumps, and that a window at rest does
//! nothing.
#![cfg(feature = "headless")]

use sagui::core::render::{RenderCommand, RenderList};
use sagui::core::tree::UiTree;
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
