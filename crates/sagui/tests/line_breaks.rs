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
