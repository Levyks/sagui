use sagui::headless::TestApp;
use sagui::prelude::*;
use sagui_charts::line_chart;

fn chart(width: f64, values: bool) -> TestApp {
    let chart = line_chart(vec![0.0, 60.0])
        .series("Inbound", vec![1.0, 1500.0])
        .series("Outbound", vec![2.0, f64::NAN])
        .format_value(|v| format!("{v} /s"));
    let chart = if values {
        chart.legend_values()
    } else {
        chart.legend()
    };
    let mut ui =
        TestApp::new(chart.accessible_label("Messages").height(200)).with_size(width, 200.);
    ui.pump_frame();
    ui
}

/// Where a drawn text starts.
fn at(ui: &TestApp, wanted: &str) -> Rect {
    let runs = ui.text_runs();
    let run = runs.iter().find(|run| run.text == wanted);
    run.unwrap_or_else(|| panic!("{wanted:?} in {:?}", ui.drawn_texts()))
        .bounds
}

#[test]
fn the_legend_is_at_the_end_side_and_wraps() {
    let ui = chart(600., false);
    let (first, second) = (at(&ui, "Inbound"), at(&ui, "Outbound"));
    assert_eq!(first.y0, second.y0);
    assert!(first.x1 < second.x0 && second.x1 > 560., "{second:?}");
    let narrow = chart(120., false);
    let (first, second) = (at(&narrow, "Inbound"), at(&narrow, "Outbound"));
    assert!(second.y0 > first.y0);
}

#[test]
fn the_legend_can_say_the_latest_value() {
    let ui = chart(600., true);
    at(&ui, "Inbound  1500 /s");
    // The last value there is, over a gap.
    at(&ui, "Outbound  2 /s");
}
