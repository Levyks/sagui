use std::panic::{AssertUnwindSafe, catch_unwind};

use sagui::core::render::RenderList;
use sagui::headless::TestApp;
use sagui::widget_prelude::*;
use sagui_site_demos::{DEMOS, theme};

/// Every demo, at the size it has on a wide page and on a phone.
#[test]
fn nothing_is_cut_off_and_everything_has_a_name() {
    // Made here, so that it outlives each demo.
    sagui_site_demos::language();
    let mut wrong = Vec::new();
    for line in include_str!("../sizes.txt").lines() {
        let mut parts = line.split_whitespace();
        let name = parts.next().unwrap();
        let mut number = || parts.next().map(|n| n.parse::<f64>().unwrap());
        let (width, height) = (number().unwrap(), number().unwrap());
        let phone = (350.0_f64.min(width), number().unwrap_or(height));
        // Only in the browser: see demos.rs.
        if name == "web_page" {
            continue;
        }
        let (_, build) = DEMOS.iter().find(|(id, _)| *id == name).expect(name);
        for (width, height) in [(width, height), phone] {
            let density = if name.starts_with("phone_") { 2 } else { 0 };
            let ui = TestApp::builder()
                .size(width, height)
                .theme(theme(false, false, 0, -1.0, density))
                .mount(*build);
            // Collected, so that one run names them all.
            // What the inspector finds, such as a text under a button: the layout does not
            // know of it.
            let mut tree = UiTree::new();
            tree.set_theme(theme(false, false, 0, -1.0, density));
            let root = tree.mount(|tree| build().build(tree));
            tree.set_root(root);
            tree.layout(Size::new(width, height));
            tree.paint(&mut RenderList::new());
            for problem in sagui_inspect::problems::all(&tree, None) {
                // The ends of a range are small on purpose, and tabs without room are in
                // a menu.
                if ["small", "empty"].contains(&problem.kind.as_str()) {
                    continue;
                }
                let (widget, what) = (&problem.widget, &problem.what);
                wrong.push(format!("{name} at {width} x {height}: {widget}: {what}"));
            }
            for check in [TestApp::expect_no_overflow, TestApp::assert_accessible] {
                if let Err(why) = catch_unwind(AssertUnwindSafe(|| check(&ui))) {
                    let why = why.downcast::<String>().unwrap();
                    wrong.push(format!("{name} at {width} x {height}: {why}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
