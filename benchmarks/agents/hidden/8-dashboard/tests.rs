mod common;
use common::*;
use sagui::headless::TestApp;
use sagui::prelude::{Point, Rect};
const SIZES: [(f64, f64); 2] = [(360., 560.), (1200., 800.)];
fn at(ui: &TestApp, text: &str) -> Rect { ui.text_runs().iter().find(|t| t.text == text).unwrap_or_else(|| panic!("no {text}")).bounds }
#[test] fn pictures() { shots(SIZES, |ui| { choose(ui, "Month"); ui.wheel_at(Point::new(180., 520.), 0., -200.); }) }
#[test] fn sound_layout() { sound(SIZES, |ui| choose(ui, "Month")) }
#[test] fn numbers_follow_the_period() {
    let mut ui = open(1200., 800.); for t in ["Overview", "Revenue", "$4,200", "+12%", "Orders", "86", "Returns", "Visitors", "1,930"] { see(&ui, t) }
    choose(&mut ui, "Month"); for t in ["$17,900", "+8%", "341", "19", "8,210", "+11%"] { see(&ui, t) } no_see(&ui, "$4,200");
}
#[test] fn one_row_when_wide() { let ui = open(1200., 800.); let r = ["Revenue", "Orders", "Returns", "Visitors"].map(|t| at(&ui, t)); assert!(r.iter().all(|b| (b.y0 - r[0].y0).abs() < 1.)); let gaps = [r[1].x0 - r[0].x0, r[2].x0 - r[1].x0, r[3].x0 - r[2].x0]; assert!(gaps.iter().all(|g| (g - gaps[0]).abs() < 2.), "{gaps:?}"); }
#[test] fn narrow_is_whole() {
    let mut ui = open(360., 560.); for month in [false, true] { if month { choose(&mut ui, "Month") }
        let mut xs: Vec<i64> = ["Revenue", "Orders", "Returns", "Visitors"].iter().map(|t| at(&ui, t).x0.round() as i64).collect(); xs.sort(); xs.dedup(); assert!(xs.len() <= 2, "{xs:?}");
        for t in ui.text_runs() { assert!(t.bounds.x1 <= 360.5 && t.bounds.x0 >= 0., "{t:?}") } }
}
#[test] fn activity_scrolls_alone() {
    let mut ui = open(360., 560.); see(&ui, "Recent activity"); let title = at(&ui, "Overview");
    wheel_to(&mut ui, "Order #1001", "Order #1020");
    see(&ui, "Order #1020"); see(&ui, "$250.00"); assert_eq!(title.y0, at(&ui, "Overview").y0); assert!(title.y0 >= 0.);
}
