//! The value of a choice needs no default.
#![cfg(feature = "headless")]

use sagui::headless::TestApp;
use sagui::prelude::*;

#[derive(Clone, Copy, PartialEq)]
enum Plan {
    Free,
    Pro,
}

#[test]
fn a_choice_needs_no_default_value() {
    let plan = signal(Plan::Free);
    let name = |p: &Plan| match p {
        Plan::Free => "Free",
        Plan::Pro => "Pro",
    };
    let mut ui = TestApp::builder().mount(move || {
        col![
            radio_group([Plan::Free, Plan::Pro], plan).format_label(move |p| name(p).to_owned()),
            segmented([Plan::Free, Plan::Pro], plan)
                .format_label(move |p| format!("{} plan", name(p))),
        ]
    });
    ui.radio("Pro").click();
    assert!(plan.get_untracked() == Plan::Pro);
}
