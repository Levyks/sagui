use sagui::core::accesskit::Role;
use sagui::headless::TestApp;
use sagui::prelude::*;
use sagui_charts::{line_chart, sparkline};

fn chart(values: RwSignal<Vec<f64>>) -> TestApp {
    let times: Vec<f64> = (0..5000).map(|i| f64::from(i) * 60.).collect();
    let mut ui = TestApp::new(
        line_chart(times)
            .series("In", values)
            .area()
            .accessible_label("Messages")
            .height(200),
    )
    .with_size(600., 200.);
    ui.pump_frame();
    ui
}

fn data() -> Vec<f64> {
    let mut values: Vec<f64> = (0..5000).map(|i| f64::from(i % 10)).collect();
    values[2000] = 90.;
    values[3000] = f64::NAN;
    values
}

fn value(ui: &mut TestApp) -> String {
    let node = ui.by_role(Role::Slider).name("Messages").resolve().node;
    node.value().unwrap_or_default().to_owned()
}

#[test]
fn keys_move_along_the_points_and_the_tooltip_lists_them() {
    let mut ui = chart(signal(data()));
    let summary = ui.by_role(Role::Slider).resolve().node;
    let summary = summary.description().unwrap();
    assert!(
        summary.contains("In: latest 9, lowest 0, highest 90"),
        "{summary}"
    );
    ui.press_key(Key::Tab, Modifiers::empty());
    ui.press_key(Key::Home, Modifiers::empty());
    assert!(value(&mut ui).ends_with("In 0"));
    ui.press_key(Key::Right, Modifiers::empty());
    assert!(value(&mut ui).ends_with("In 1"));
    ui.pump_frame();
    ui.expect_text("In  1");
    ui.press_key(Key::Escape, Modifiers::empty());
    ui.pump_frame();
    assert!(!ui.drawn_texts().contains(&"In  1"));
    ui.assert_accessible();
    ui.expect_no_overflow();
}

#[test]
fn the_pointer_shows_the_nearest_time_and_rest_draws_nothing() {
    let values = signal(data());
    let mut ui = chart(values);
    let frames = ui.frames_rendered();
    ui.pump_frame();
    assert_eq!(ui.frames_rendered(), frames);
    let bounds = ui.by_role(Role::Slider).bounds();
    ui.move_to(Point::new(bounds.x1 - 8., bounds.center().y));
    ui.pump_frame();
    ui.expect_text("In  9");
    ui.move_to(Point::new(bounds.x1 + 50., bounds.y1 + 50.));
    ui.pump_frame();
    assert!(!ui.drawn_texts().contains(&"In  9"));
    values.set(vec![f64::NAN; 5000]);
    ui.pump_frame();
    let node = ui.by_role(Role::Slider).resolve().node;
    assert!(node.description().unwrap().contains("In: No data"));
}

#[test]
fn thousands_of_points_draw_as_many_as_the_pixels_show() {
    let ui = chart(signal(data()));
    let points: usize = ui
        .commands()
        .iter()
        .map(|command| match command {
            sagui::core::render::RenderCommand::StrokePath { path, .. } => {
                path.flatten_points().len()
            }
            _ => 0,
        })
        .sum();
    assert!((500..3000).contains(&points), "{points}");
}

#[test]
fn empty_charts_and_sparklines_are_fine() {
    let values = signal(Vec::<f64>::new());
    let mut ui = TestApp::new(col![
        line_chart(Vec::new()).series("A", Vec::new()),
        sparkline(values).area().accessible_label("Load"),
    ]);
    ui.pump_frame();
    ui.expect_text("No data");
    values.set(vec![1., 3., f64::NAN, 2.]);
    ui.pump_frame();
    let node = ui.by_role(Role::Image).name("Load").resolve().node;
    assert_eq!(node.description(), Some("latest 2, lowest 1, highest 3"));
    ui.assert_accessible();
}

/// The centre of the last dot drawn, that of the point under the pointer.
fn dot(ui: &TestApp) -> Option<Point> {
    use sagui::core::render::RenderCommand;
    let mut dots = ui.commands().iter().filter_map(|command| match command {
        RenderCommand::FillCircle { center, radius, .. } if *radius == 3.5 => Some(*center),
        _ => None,
    });
    // The tooltip repeats it after the one on the line.
    dots.next()
}

fn few(reduced: bool) -> TestApp {
    let chart = line_chart(vec![0., 60., 120., 180., 240.])
        .series("In", vec![0., 10., 0., 10., 0.])
        .accessible_label("Messages")
        .height(200);
    let mut ui = TestApp::builder()
        .size(600, 200)
        .reduced_motion(reduced)
        .mount(move || chart);
    ui.pump_frame();
    ui
}

#[test]
fn the_dot_glides_to_the_next_point() {
    use std::time::Duration;
    let mut ui = few(false);
    let bounds = ui.by_role(Role::Slider).bounds();
    let at = |part: f64| Point::new(bounds.x1 - 8. - (1. - part) * 500., bounds.center().y);
    ui.move_to(at(0.5));
    ui.pump_frame();
    // It appears in its place.
    let first = dot(&ui).unwrap();
    ui.advance_time(Duration::from_millis(8));
    ui.pump_frame();
    assert_eq!(dot(&ui), Some(first));

    ui.move_to(at(0.75));
    ui.pump_frame();
    // The text is that of the new point at once.
    ui.expect_text("In  10");
    let mut places = vec![first];
    for _ in 0..60 {
        ui.advance_time(Duration::from_millis(8));
        ui.pump_frame();
        places.push(dot(&ui).unwrap());
    }
    let last = *places.last().unwrap();
    assert!(places.is_sorted_by(|a, b| a.x <= b.x), "{places:?}");
    let between = places
        .iter()
        .filter(|p| p.x > first.x + 1. && p.x < last.x - 1.);
    assert!(between.count() > 8, "{places:?}");
    assert!(places.is_sorted_by(|a, b| a.y >= b.y), "{places:?}");
    // It has arrived, and nothing is drawn any more.
    let frames = ui.frames_rendered();
    ui.advance_time(Duration::from_millis(100));
    ui.pump_frame();
    assert_eq!(ui.frames_rendered(), frames);

    // Leaving and coming back does not bring it from where it was.
    ui.move_to(Point::new(bounds.x1 + 50., bounds.y1 + 50.));
    ui.pump_frame();
    // It fades out where it was.
    assert_eq!(dot(&ui), Some(last));
    for _ in 0..20 {
        ui.advance_time(Duration::from_millis(8));
        ui.pump_frame();
    }
    assert_eq!(dot(&ui), None);
    ui.move_to(at(0.5));
    ui.pump_frame();
    assert_eq!(dot(&ui), Some(first));
}

#[test]
fn the_dot_jumps_with_reduced_motion() {
    let mut ui = few(true);
    let bounds = ui.by_role(Role::Slider).bounds();
    let y = bounds.center().y;
    ui.move_to(Point::new(bounds.x1 - 8. - 125., y));
    ui.pump_frame();
    let there = dot(&ui).unwrap();
    ui.move_to(Point::new(bounds.x1 - 8., y));
    ui.pump_frame();
    let end = dot(&ui).unwrap();
    assert!(end.x > there.x + 100.);
    ui.pump_frame();
    assert_eq!(dot(&ui), Some(end));
}

/// Jagged values, less than 3 DIPs apart: a graph in half a window.
#[test]
fn the_dots_are_calm_over_jagged_values() {
    use std::time::Duration;
    let values = |i: u32| if i.is_multiple_of(2) { 10. } else { 90. };
    let chart = line_chart((0..105).map(f64::from).collect::<Vec<_>>())
        .series("In", (0..105).map(values).collect::<Vec<_>>())
        .accessible_label("Messages")
        .height(200);
    let mut ui = TestApp::builder()
        .size(310, 200)
        .reduced_motion(false)
        .mount(move || chart);
    ui.pump_frame();
    let mut places = Vec::new();
    for frame in 0..60 {
        ui.move_to(Point::new(100. + f64::from(frame) * 2.5, 100.));
        ui.advance_time(Duration::from_millis(7));
        ui.pump_frame();
        places.push(dot(&ui).unwrap());
    }
    for pair in places.windows(2).skip(20) {
        // The points are 140 DIPs above one another and the pointer moves 2.5 a frame.
        let (x, y) = (pair[1].x - pair[0].x, pair[1].y - pair[0].y);
        assert!((1.5..3.5).contains(&x), "{x} in {places:?}");
        assert!(y.abs() < 40., "{y} in {places:?}");
    }
}

/// The box around the values, and how strongly it shows.
fn values_box(ui: &TestApp) -> Option<(Rect, u8)> {
    use sagui::core::render::RenderCommand;
    let mut boxes = ui
        .commands()
        .iter()
        .rev()
        .filter_map(|command| match command {
            RenderCommand::FillRoundedRect {
                rect,
                brush: Brush::Solid(color),
            } => Some((rect.rect(), color.a)),
            _ => None,
        });
    boxes.next()
}

#[test]
fn the_values_follow_the_pointer_and_fade() {
    use std::time::Duration;
    let mut ui = few(false);
    let frame = |ui: &mut TestApp| {
        ui.advance_time(Duration::from_millis(30));
        ui.pump_frame();
    };
    ui.move_to(Point::new(60., 100.));
    ui.pump_frame();
    frame(&mut ui);
    let faint = values_box(&ui).unwrap().1;
    (0..5).for_each(|_| frame(&mut ui));
    let (first, full) = values_box(&ui).unwrap();
    assert!(0 < faint && faint < full, "{faint} {full}");

    // The nearest time stays the same, the values move at once.
    ui.move_to(Point::new(70., 100.));
    ui.pump_frame();
    assert_eq!(values_box(&ui).unwrap().0.x0, first.x0 + 10.);
    // On whole pixels, as text is.
    ui.move_to(Point::new(70.4, 100.));
    ui.pump_frame();
    assert_eq!(values_box(&ui).unwrap().0.x0, first.x0 + 10.);
    // From "In  0" to "In  10" and back it does not get narrower.
    ui.move_to(Point::new(170., 100.));
    ui.pump_frame();
    ui.expect_text("In  10");
    let wide = values_box(&ui).unwrap().0.width();
    ui.move_to(Point::new(60., 100.));
    ui.pump_frame();
    ui.expect_text("In  0");
    assert_eq!(values_box(&ui).unwrap().0.width(), wide);

    ui.move_to(Point::new(1000., 1000.));
    frame(&mut ui);
    frame(&mut ui);
    assert!(values_box(&ui).unwrap().1 < full);
    (0..5).for_each(|_| frame(&mut ui));
    assert_eq!(values_box(&ui), None);
    let frames = ui.frames_rendered();
    frame(&mut ui);
    assert_eq!(ui.frames_rendered(), frames);
}

#[test]
fn local_time_is_that_of_each_moment() {
    // One hour more from the second time on.
    let clock = |t: i64| if t < 7200 { 3600 } else { 7200 };
    let mut ui = TestApp::builder().size(400, 240).mount(move || {
        line_chart(vec![0., 7200., 14_400.])
            .series("In", vec![1., 2., 3.])
            .clock(clock)
            .accessible_label("Messages")
            .height(200)
    });
    ui.press_key(Key::Tab, Modifiers::empty());
    let mut seen = Vec::new();
    for key in [Key::Home, Key::Right, Key::Right] {
        ui.press_key(key, Modifiers::empty());
        ui.pump_frame();
        seen.push(
            ui.text_runs()
                .iter()
                .map(|run| run.text.clone())
                .collect::<Vec<_>>(),
        );
    }
    for (texts, time) in seen.iter().zip(["01:00 AM", "04:00 AM", "06:00 AM"]) {
        // The line of the values comes after the axis.
        assert!(
            texts.iter().rev().take(2).any(|text| text == time),
            "{time}: {texts:?}"
        );
    }
}

#[test]
fn local_time_asks_the_clock_of_the_user() {
    let mut ui = TestApp::builder()
        .size(400, 240)
        .utc_offset(-3 * 3600)
        .mount(|| {
            line_chart(vec![43_200., 43_260.])
                .series("In", vec![1., 2.])
                .local_time()
                .accessible_label("Messages")
                .height(200)
        });
    ui.press_key(Key::Tab, Modifiers::empty());
    ui.press_key(Key::Home, Modifiers::empty());
    ui.pump_frame();
    ui.expect_text("09:00 AM");
}
