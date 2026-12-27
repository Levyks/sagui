//! Where the text that wraps ends its lines, outside `text_block`.
#![cfg(feature = "headless")]

use sagui::headless::TestApp;
use sagui::prelude::*;

#[test]
fn markup_wraps_inside_a_run_and_keeps_punctuation_with_its_word() {
    let ui = TestApp::builder().size(120, 300).mount(|| {
        markup_text_block(vec![
            Run::new("Saved to "),
            Run::new("C:/Users/maria/documents/report").bold(),
            Run::new("."),
        ])
    });
    let drawn = ui.drawn_texts();
    assert!(drawn.len() > 3, "the long run is broken: {drawn:?}");
    assert!(
        drawn.iter().any(|piece| piece.ends_with('/')),
        "at its slashes: {drawn:?}"
    );
    assert!(!drawn.contains(&".") || drawn.windows(2).any(|w| w == ["report", "."]));
    assert_eq!(
        drawn.concat(),
        "Saved to C:/Users/maria/documents/report.",
        "no character is added or lost"
    );
}

#[derive(Clone, PartialEq)]
struct File {
    path: String,
}

#[test]
fn a_wrapped_table_cell_breaks_a_path_at_its_slashes() {
    let files = signal(vec![File {
        path: "C:/Users/maria/documents/quarterly".into(),
    }]);
    let ui = TestApp::builder().size(140, 300).mount(|| {
        table(files, |f: &File| f.path.clone())
            .columns([Column::text("Path", |f: &File| &f.path).width(100).wrap()])
    });
    let drawn = ui.drawn_texts();
    assert!(drawn.iter().any(|line| line.ends_with('/')), "{drawn:?}");
    assert!(!drawn.iter().any(|line| line.contains('…')), "{drawn:?}");
}

const JSON: &str = "{\n  \"order\": 1,\n  \"note\":   \"first\"\n}";

#[test]
fn wrapping_changes_nothing_where_everything_fits() {
    let runs = |view: sagui::widgets::TextBlock| {
        let ui = TestApp::builder().size(400, 200).mount(|| col![view]);
        let runs = ui.text_runs().into_iter();
        runs.map(|run| (run.text, run.bounds)).collect::<Vec<_>>()
    };
    let make = || text_block(JSON).monospace();
    assert_eq!(runs(make())[1].0, "  \"order\": 1,");
    assert_eq!(runs(make().wrap()), runs(make()));
    for side in [TextAlignment::Center, TextAlignment::Right] {
        let lines = |wrap: bool| {
            let view = make().alignment(side).width(300);
            runs(if wrap { view.wrap() } else { view })
        };
        assert_eq!(lines(true), lines(false));
    }
}

#[test]
fn a_wrapped_text_is_copied_as_it_was_given() {
    let mut ui = TestApp::builder()
        .size(90, 300)
        .mount(|| col![text_block(JSON).monospace().wrap().selectable(true)]);
    let at = ui.text_runs()[0].bounds.center();
    ui.click_at(at);
    assert_eq!(ui.clipboard_text().as_deref(), Some(JSON));
}

#[test]
fn a_shortened_line_keeps_its_indentation() {
    let ui = TestApp::builder().size(120, 300).mount(|| {
        col![
            text_block("a\n    devices.production.request")
                .wrapping(TextWrapping::NoWrap)
                .trimming(TextTrimming::MiddleEllipsis)
        ]
    });
    let drawn = ui.drawn_texts();
    assert!(drawn[1].starts_with("    d"), "{drawn:?}");
}

#[test]
fn a_wrapped_table_cell_keeps_the_indentation() {
    let rows = signal(vec![JSON.to_owned()]);
    let ui = TestApp::builder().size(300, 300).mount(|| {
        table(rows, |r: &String| r.clone())
            .columns([Column::text("Body", |r: &String| r).width(250).wrap()])
    });
    let drawn = ui.drawn_texts();
    assert!(drawn.contains(&"  \"note\":   \"first\""), "{drawn:?}");
}
