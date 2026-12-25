//! Small gaps a real application found.
#![cfg(feature = "headless")]

use sagui::headless::TestApp;
use sagui::prelude::*;

#[test]
fn wrap_panel_aligns_the_items_of_each_line() {
    let tops = |align: Option<Alignment>| {
        let mut ui = TestApp::builder().size(300, 300).mount(move || {
            let panel = wrap_panel((
                text("a").size(200.0, 40.0).test_id("tall"),
                text("b").size(80.0, 20.0).test_id("short"),
                text("c").size(200.0, 20.0).test_id("next"),
                text("d").size(80.0, 30.0).test_id("last"),
            ));
            let panel = match align {
                Some(align) => panel.align(align),
                None => panel,
            };
            col![panel]
        });
        ["tall", "short", "next", "last"].map(|id| {
            let r = ui.by_test_id(id).bounds();
            (r.y0, r.height())
        })
    };
    assert_eq!(tops(None), [(0., 40.), (0., 20.), (40., 20.), (40., 30.)]);
    assert_eq!(tops(Some(Alignment::Start)), tops(None));
    assert_eq!(
        tops(Some(Alignment::Center)),
        [(0., 40.), (10., 20.), (45., 20.), (40., 30.)]
    );
    assert_eq!(
        tops(Some(Alignment::End)),
        [(0., 40.), (20., 20.), (50., 20.), (40., 30.)]
    );
}

#[test]
fn every_reader_has_what_a_signal_has_for_reading() {
    let source = signal(1);
    let memo = Memo::new(move || source.get() * 2);
    let read = source.read_only();
    let binding = Binding::new(move || source.get(), move |v| source.set(v));
    let changes = signal(0);
    let followed = binding.clone();
    Effect::new(move || {
        memo.get_untracked();
        read.get_untracked();
        followed.get_untracked();
        followed.with_untracked(|_| ());
        changes.update(|n| *n += 1);
    });
    let runs = changes.get_untracked();
    let before = (memo.revision(), read.revision());
    source.set(5);
    assert_eq!(changes.get_untracked(), runs, "nothing was followed");
    assert_eq!((memo.get_untracked(), binding.get_untracked()), (10, 5));
    assert!(memo.revision() > before.0 && read.revision() > before.1);
    assert!(memo.is_alive() && read.is_alive());
}

#[test]
fn radios_and_segments_are_found_by_their_text() {
    let chosen = signal("Day");
    let mut ui = TestApp::builder().mount(move || {
        col![
            radio_group(["Day", "Week"], chosen).label(|s| s),
            segmented(["List", "Grid"], signal("List")).label(|s| s),
        ]
    });
    ui.radio("Week").click();
    assert_eq!(chosen.get(), "Week");
    ui.radio("Grid").click();
}
