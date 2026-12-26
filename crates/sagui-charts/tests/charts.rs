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
fn the_dot_glides_along_the_line() {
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
    for p in &places {
        let part = (p.x - first.x) / (last.x - first.x);
        let line = first.y + (last.y - first.y) * part;
        assert!((p.y - line).abs() < 0.01, "{p:?} is not on the line");
    }
    // It has arrived, and nothing is drawn any more.
    let frames = ui.frames_rendered();
    ui.advance_time(Duration::from_millis(100));
    ui.pump_frame();
    assert_eq!(ui.frames_rendered(), frames);

    // Leaving and coming back does not bring it from where it was.
    ui.move_to(Point::new(bounds.x1 + 50., bounds.y1 + 50.));
    ui.pump_frame();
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
