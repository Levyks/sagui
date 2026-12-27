#![cfg(feature = "headless")]

use sagui::{core::host::fix_utc_offset, headless::TestApp, prelude::*, utc_offset};

#[test]
fn a_test_fixes_the_offset() {
    let mut ui = TestApp::builder()
        .utc_offset(-3 * 3600)
        .mount(|| text(utc_offset(0).to_string()));
    ui.by_text("-10800").expect_count(1);
    fix_utc_offset(None);
    assert!(utc_offset(1_798_385_400).abs() <= 14 * 3600);
}
