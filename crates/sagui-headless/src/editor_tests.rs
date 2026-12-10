//! Tests for syntax highlighting, read-only mode, word wrap and horizontal scrolling
//! of `MultiLineTextBox` / `SyntaxViewer`.

use super::*;
use sagui_core::color::Color;
use sagui_core::style::FontFamily;
use sagui_widgets::{SyntaxLanguage, syntax_viewer, vstack};

/// All `(text, origin, color, font family)` draw-text commands of the last frame.
fn texts(app: &TestHarness) -> Vec<(String, Point, Color, FontFamily)> {
    app.commands()
        .iter()
        .filter_map(|c| match c {
            RenderCommand::DrawText {
                text,
                origin,
                color,
                font,
                ..
            } => Some((text.clone(), *origin, *color, font.family.clone())),
            _ => None,
        })
        .collect()
}

fn find_text(app: &TestHarness, needle: &str) -> (String, Point, Color, FontFamily) {
    texts(app)
        .into_iter()
        .find(|(t, ..)| t == needle)
        .unwrap_or_else(|| panic!("{needle:?} not drawn; drawn: {:?}", app.drawn_texts()))
}

#[test]
fn syntax_viewer_highlights_xml_across_lines_and_placeholders() {
    let code = "<?xml version=\"1.0\"?>\n<!-- multi\nline -->\n<id attr=\"{{value}}\">&amp;</id>";
    let app = TestHarness::new(
        vstack((syntax_viewer(code)
            .language(SyntaxLanguage::Xml)
            .size(380.0, 200.0),))
        .padding(4.0),
    );
    let pi = find_text(&app, "<?xml version=\"1.0\"?>");
    let c1 = find_text(&app, "<!-- multi");
    let c2 = find_text(&app, "line -->");
    let tag = find_text(&app, "<id");
    let ph = find_text(&app, "{{value}}");
    let ent = find_text(&app, "&amp;");
    assert_eq!(c1.2, c2.2, "comment color carries to the next line");
    assert_ne!(pi.2, tag.2);
    assert_ne!(ph.2, tag.2);
    assert_ne!(ent.2, tag.2);
    assert_eq!(tag.3, FontFamily::Monospace);
}
