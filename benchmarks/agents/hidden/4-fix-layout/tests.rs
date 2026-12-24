mod common;
use common::*;
const SIZES: [(f64, f64); 2] = [(360., 480.), (800., 600.)];
#[test] fn pictures() { shots(SIZES, |ui| { ui.button("Check requirements first").click(); ui.wheel_at(sagui::prelude::Point::new(180., 440.), 0., -400.); }) }
#[test] fn sound_layout() { sound(SIZES, |ui| ui.button("Start the migration").click()) }
#[test] fn buttons_work() {
    for (w, h) in SIZES { let mut ui = open(w, h);
        for (b, said) in [("Start the migration", "Running"), ("Check requirements first", "Checked"), ("Download the report", "Downloaded")] {
            let r = ui.button(b).bounds(); assert!(r.x0 >= 0. && r.x1 <= w && r.y1 <= h, "{b} at {r:?}");
            ui.button(b).click(); ui.run_until_idle(); see(&ui, said);
        } }
}
#[test] fn description_is_whole() {
    let ui = open(360., 480.);
    let runs: Vec<_> = ui.text_runs().into_iter().filter(|t| "This moves all meters, readings and users to the new platform. Nobody can sign in while it runs. It takes about forty minutes and can be stopped at any time, in which case everything goes back to how it was.".contains(t.text.trim()) && t.text.trim().len() > 3).collect();
    let chars: usize = runs.iter().map(|t| t.text.split_whitespace().map(str::len).sum::<usize>()).sum();
    assert!(chars >= 160, "only {chars} letters painted");
    for t in runs { assert!(t.bounds.x1 <= 360. && t.bounds.y1 <= 480., "{t:?}") }
}
#[test] fn status_is_whole_and_at_the_right() {
    for (w, h) in SIZES { let ui = open(w, h);
        let ends: Vec<f64> = ui.text_runs().iter().filter(|t| t.text == "Finished" && t.visible_bounds().height() > 5.).map(|t| { assert!(t.bounds.x1 <= t.clip.x1 + 0.5 && t.bounds.x1 <= w, "{t:?}"); t.bounds.x1 }).collect();
        assert!(!ends.is_empty()); assert!(ends.iter().all(|x| (x - ends[0]).abs() < 1. && *x > w - 60.), "{ends:?}");
    }
}
#[test] fn steps_scroll_alone() {
    let mut ui = open(360., 480.);
    wheel_to(&mut ui, "Step 1:", "Step 15");
    see(&ui, "Step 15"); for t in ["Migration of", "This moves", "Start the migration"] { see(&ui, t) }
}
