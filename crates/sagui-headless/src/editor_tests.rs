//! Tests for syntax highlighting, read-only mode, word wrap and horizontal scrolling
//! of `MultiLineTextBox` / `CodeBox`.

use super::*;
use sagui_core::color::Color;
use sagui_core::style::FontFamily;
use sagui_widgets::{code_box, syntax, vstack};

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
        vstack((code_box(code)
            .language(syntax::XML)
            .highlight_placeholders(true)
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

// ---------------------------------------------------------------------------
// MultiLineTextBox
// ---------------------------------------------------------------------------

use sagui_core::reactive::RwSignal;
use sagui_core::render::{ApproximateTextMeasurer, TextMeasurer};
use sagui_core::style::FontSpec;
use sagui_core::tree::NodeRef;
use sagui_widgets::multi_line_text_box;
use std::cell::Cell;
use std::rc::Rc;

const CTRL: Modifiers = Modifiers::CTRL;
const NONE: Modifiers = Modifiers::empty();
const SHIFT: Modifiers = Modifiers::SHIFT;

/// `ApproximateTextMeasurer` metrics: proportional advance `0.56em`, monospace `0.6em`,
/// line height `max(1.25em * 1.1, 1.3em)`.
const FONT: f64 = 14.0;
const PROP_W: f64 = FONT * 0.56;
/// Advance in the code style, which is a point smaller than the body.
const MONO_W: f64 = 13.0 * 0.6;
const LINE_H: f64 = FONT * 1.25 * 1.1;
/// Text origin inside the box: padding (10, 8).
const PAD_X: f64 = 10.0;
const PAD_Y: f64 = 8.0;

fn editor(
    text: RwSignal<String>,
    build: impl FnOnce(
        sagui_widgets::multiline_textbox::MultiLineTextBox,
    ) -> sagui_widgets::multiline_textbox::MultiLineTextBox,
) -> (TestHarness, NodeId) {
    let id_ref = NodeRef::new();
    let app = TestHarness::new(
        vstack((build(multi_line_text_box(text)).bind_ref(id_ref.clone()),)).padding(10.0),
    )
    .with_size(600.0, 400.0);
    let id = id_ref.id().unwrap();
    (app, id)
}

/// [`editor`] with a code box, without line numbers unless `build` turns them on.
fn coder(
    text: RwSignal<String>,
    build: impl FnOnce(sagui_widgets::CodeBox) -> sagui_widgets::CodeBox,
) -> (TestHarness, NodeId) {
    let id_ref = NodeRef::new();
    let field = code_box(text).line_numbers(false).size(320.0, 110.0);
    let app = TestHarness::new(vstack((build(field).bind_ref(id_ref.clone()),)).padding(10.0))
        .with_size(600.0, 400.0);
    let id = id_ref.id().unwrap();
    (app, id)
}

fn focus(app: &mut TestHarness, id: NodeId) {
    app.press_key(Key::Tab, NONE);
    assert_eq!(app.focused(), Some(id));
}

/// Caret rectangles (1.5px wide fills) of the last frame.
fn carets(app: &TestHarness) -> Vec<Rect> {
    app.commands()
        .iter()
        .filter_map(|c| match c {
            RenderCommand::FillRect { rect, .. } if (rect.width() - 1.5).abs() < 1e-6 => {
                Some(*rect)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn textbox_language_paints_token_runs_in_monospace_at_char_offsets() {
    let text = RwSignal::new("<a x=\"{{v}}\">t</a>".to_owned());
    let (mut app, id) = coder(text, |b| {
        b.language(syntax::XML)
            .highlight_placeholders(true)
            .size(400.0, 120.0)
    });
    let b = app.bounds_of(id);
    let tag = find_text(&app, "<a");
    let ph = find_text(&app, "{{v}}");
    assert_eq!(tag.3, FontFamily::Monospace);
    assert_eq!(ph.3, FontFamily::Monospace);
    assert_ne!(tag.2, ph.2, "placeholder has its own color");
    assert!((tag.1.x - (b.x0 + PAD_X)).abs() < 1e-6);
    assert!(
        (ph.1.x - tag.1.x - 6.0 * MONO_W).abs() < 1e-6,
        "run at xs[6]"
    );

    // Clicking measures with the same monospace advance: land between '{' (col 6) and '{' (col 7).
    focus(&mut app, id);
    app.click_at(Point::new(ph.1.x + MONO_W * 0.9, b.y0 + PAD_Y + 4.0));
    app.type_text("|");
    assert_eq!(text.get(), "<a x=\"{|{v}}\">t</a>");
}

#[test]
fn textbox_without_language_draws_whole_rows_in_system_font() {
    let text = RwSignal::new("plain <a> {{v}}".to_owned());
    let (app, _id) = editor(text, |b| b);
    let row = find_text(&app, "plain <a> {{v}}");
    assert_eq!(row.3, FontFamily::System);
}

#[test]
fn textbox_language_is_reactive() {
    let text = RwSignal::new("<a/>".to_owned());
    let lang = RwSignal::new(syntax::PLAIN);
    let (mut app, _id) = coder(text, |b| b.language(move || lang.get()));
    let before = find_text(&app, "<a/>");
    lang.set(syntax::XML);
    app.pump_frame();
    let after = find_text(&app, "<a/>");
    assert_ne!(before.2, after.2);
}

#[test]
fn textbox_read_only_allows_selection_and_copy_but_no_edits() {
    let text = RwSignal::new("alpha\nbeta".to_owned());
    let (mut app, id) = editor(text, |b| b.read_only(true));
    focus(&mut app, id);
    assert!(carets(&app).is_empty(), "no caret in read-only mode");

    app.type_text("x");
    app.press_key(Key::Enter, NONE);
    app.press_key(Key::Backspace, NONE);
    app.press_key(Key::Delete, NONE);
    assert_eq!(text.get(), "alpha\nbeta");

    app.press_key(Key::Char('a'), CTRL);
    app.press_key(Key::Char('c'), CTRL);
    assert_eq!(app.clipboard_text().as_deref(), Some("alpha\nbeta"));

    app.set_clipboard_text("PASTED");
    app.press_key(Key::Char('v'), CTRL);
    app.press_key(Key::Char('x'), CTRL);
    app.press_key(Key::Char('z'), CTRL);
    assert_eq!(text.get(), "alpha\nbeta");
    assert_eq!(app.clipboard_text().as_deref(), Some("PASTED"));

    // Keyboard selection still works: select "beta" with Down + Shift+End.
    app.press_key(Key::Down, NONE);
    app.press_key(Key::Home, NONE);
    app.press_key(Key::End, Modifiers::SHIFT);
    app.press_key(Key::Char('c'), CTRL);
    assert_eq!(app.clipboard_text().as_deref(), Some("beta"));

    // Context menu on the selection: Copy works, Paste is disabled.
    let b = app.bounds_of(id);
    let on_selection = Point::new(b.x0 + 30.0, b.y0 + PAD_Y + LINE_H * 1.5);
    app.right_click_at(on_selection);
    assert!(app.has_open_popups());
    let copy = find_text(&app, "Copy").1;
    let paste = find_text(&app, "Paste").1;
    app.set_clipboard_text("");
    app.click_at(Point::new(copy.x + 2.0, copy.y + 4.0));
    assert_eq!(app.clipboard_text().as_deref(), Some("beta"));
    app.set_clipboard_text("PASTED");
    app.right_click_at(on_selection);
    app.click_at(Point::new(paste.x + 2.0, paste.y + 4.0));
    assert_eq!(text.get(), "alpha\nbeta");
}

#[cfg(feature = "a11y")]
#[test]
fn textbox_read_only_is_reported_to_accessibility() {
    use sagui_core::accesskit::{Action, Role};
    let find = |ro: bool| {
        let (app, _) = editor(RwSignal::new("x".to_owned()), |b| b.read_only(ro));
        let tree = app.accessibility_tree();
        let (_, node) = tree
            .nodes
            .into_iter()
            .find(|(_, n)| n.role() == Role::MultilineTextInput)
            .unwrap();
        (node.is_read_only(), node.supports_action(Action::SetValue))
    };
    assert_eq!(find(true), (true, false));
    assert_eq!(find(false), (false, true));
}

/// Wraps `ApproximateTextMeasurer`, counting how many chars are measured.
#[derive(Clone)]
struct CountingMeasurer(Rc<Cell<usize>>);

impl TextMeasurer for CountingMeasurer {
    fn measure_text(&self, text: &str, font_size: f64) -> Size {
        self.0.set(self.0.get() + text.chars().count());
        ApproximateTextMeasurer.measure_text(text, font_size)
    }
    fn measure_text_styled(&self, text: &str, font_size: f64, font: &FontSpec) -> Size {
        self.0.set(self.0.get() + text.chars().count());
        ApproximateTextMeasurer.measure_text_styled(text, font_size, font)
    }
}

#[test]
fn textbox_long_line_measures_linearly_and_hit_tests_correctly() {
    let line: String = (0..2000).map(|i| (b'a' + (i % 26) as u8) as char).collect();
    let text = RwSignal::new(line.clone());
    let measured = Rc::new(Cell::new(0));
    let id_ref = NodeRef::new();
    let mut app = TestHarness::new(
        vstack((multi_line_text_box(text)
            .word_wrap(false)
            .size(400.0, 120.0)
            .bind_ref(id_ref.clone()),))
        .padding(10.0),
    )
    .with_size(600.0, 400.0)
    .with_text_measurer(CountingMeasurer(measured.clone()));
    let id = id_ref.id().unwrap();
    // O(n^2) prefix measuring would be ~2,000,000 chars.
    assert!(measured.get() < 5_000, "measured {} chars", measured.get());

    // Each edit re-measures at most a few chars (per-char widths are cached).
    focus(&mut app, id);
    let b = app.bounds_of(id);
    measured.set(0);
    app.click_at(Point::new(
        b.x0 + PAD_X + 40.0 * PROP_W + 1.0,
        b.y0 + PAD_Y + 4.0,
    ));
    app.type_text("|");
    assert!(measured.get() < 200, "measured {} chars", measured.get());
    let got = text.get();
    assert_eq!(got.find('|'), Some(40), "caret hit-tested at col 40");

    // End reveals the caret horizontally; typing lands at the very end.
    app.press_key(Key::End, NONE);
    app.type_text("Z");
    assert!(text.get().ends_with('Z'));
    let caret = carets(&app)[0];
    assert!(
        caret.x0 > b.x0 && caret.x1 < b.x1,
        "caret {caret:?} visible in {b:?}"
    );
}

#[test]
fn textbox_word_wrap_rows_navigation_line_numbers_and_reflow() {
    // Proportional advance 7.84px; view width = 210 - 20 padding - 43 gutter = 147px ≈ 18 chars.
    let text = RwSignal::new("alpha beta gamma delta epsilon zeta eta theta\nshort".to_owned());
    let (mut app, id) = coder(text, |b| {
        b.word_wrap(true).line_numbers(true).size(210.0, 300.0)
    });
    let drawn: Vec<String> = app.drawn_texts().iter().map(|s| s.to_string()).collect();
    assert!(drawn.contains(&"alpha beta gamma ".to_owned()), "{drawn:?}");
    // The overflowing space hangs at the end of its row.
    assert!(
        drawn.contains(&"delta epsilon zeta ".to_owned()),
        "{drawn:?}"
    );
    assert!(drawn.contains(&"eta theta".to_owned()), "{drawn:?}");
    // Line numbers only on each logical line's first row.
    assert_eq!(drawn.iter().filter(|t| t.trim() == "1").count(), 1);
    assert_eq!(drawn.iter().filter(|t| t.trim() == "2").count(), 1);
    let ln2 = find_text(&app, "  2").1;
    let short = find_text(&app, "short").1;
    assert!(
        (ln2.y - short.y).abs() < 1e-6,
        "number 2 on the row of `short`"
    );

    // Down moves by visual row; End stays on the visual row.
    focus(&mut app, id);
    app.press_key(Key::Char('a'), CTRL);
    app.press_key(Key::Left, NONE);
    for _ in 0..4 {
        app.press_key(Key::Up, NONE);
    }
    app.press_key(Key::Home, NONE);
    app.press_key(Key::Down, NONE);
    app.type_text("^");
    assert_eq!(
        text.get(),
        "alpha beta gamma ^delta epsilon zeta eta theta\nshort"
    );
    // Rewrapped: "^delta epsilon " / "zeta eta theta".
    app.press_key(Key::End, NONE);
    app.type_text("$");
    assert!(
        text.get()
            .starts_with("alpha beta gamma ^delta epsilon $zeta"),
        "{}",
        text.get()
    );

    // Clicking the third row hit-tests into it.
    let b = app.bounds_of(id);
    let row3 = texts(&app)
        .into_iter()
        .find(|(t, ..)| t.starts_with("$zeta"))
        .unwrap()
        .1;
    assert!(row3.y > b.y0 + PAD_Y + LINE_H * 1.5);
    app.click_at(Point::new(row3.x + PROP_W * 1.2, row3.y + 4.0));
    app.type_text("@");
    assert!(text.get().contains("$@zeta"), "{}", text.get());

    // Reflow on resize: a narrower box wraps into more rows.
    let rows_before = app.drawn_texts().len();
    let mut app = app.with_size(140.0, 400.0);
    app.pump_frame();
    assert!(
        app.drawn_texts().len() > rows_before,
        "{:?}",
        app.drawn_texts()
    );
}

#[test]
fn textbox_char_breaks_words_longer_than_the_row() {
    let text = RwSignal::new("x".repeat(60));
    let (app, _id) = editor(text, |b| b.word_wrap(true).size(200.0, 300.0));
    let rows: Vec<&str> = app.drawn_texts();
    assert!(rows.len() >= 3, "{rows:?}");
    assert_eq!(rows.iter().map(|r| r.len()).sum::<usize>(), 60);
}

#[test]
fn textbox_horizontal_scroll_wheel_caret_and_fixed_gutter() {
    let long = format!("start{}end", "-".repeat(150));
    let text = RwSignal::new(format!("{long}\nline2"));
    let (mut app, id) = coder(text, |b| b.line_numbers(true).size(300.0, 120.0));
    let b = app.bounds_of(id);
    let x0 = find_text(&app, "  1").1.x;
    let start_x = texts(&app)
        .into_iter()
        .find(|(t, ..)| t.starts_with("start"))
        .unwrap()
        .1
        .x;

    // Shift+wheel scrolls horizontally; the gutter stays put.
    app.wheel_at_with_modifiers(b.center(), 0.0, -2.0, Modifiers::SHIFT);
    let scrolled = texts(&app)
        .into_iter()
        .find(|(t, ..)| t.contains("--"))
        .unwrap();
    assert!(scrolled.1.x < start_x, "{scrolled:?}");
    assert_eq!(find_text(&app, "  1").1.x, x0);

    // Native horizontal deltas scroll too (and back).
    app.wheel_at(b.center(), 50.0, 0.0);
    let back = texts(&app)
        .into_iter()
        .find(|(t, ..)| t.starts_with("start"))
        .unwrap();
    assert_eq!(back.1.x, start_x);

    // Typing at the end keeps the caret visible horizontally.
    focus(&mut app, id);
    app.press_key(Key::Char('a'), CTRL);
    app.press_key(Key::Up, NONE);
    app.press_key(Key::End, NONE);
    app.type_text("!");
    let caret = carets(&app)[0];
    assert!(
        caret.x1 <= b.x1 && caret.x0 > b.x0 + 34.0,
        "caret {caret:?} in {b:?}"
    );
    assert!(texts(&app).iter().any(|(t, ..)| t.ends_with("end!")));

    // Home scrolls back to the start.
    app.press_key(Key::Home, NONE);
    assert!(
        texts(&app)
            .iter()
            .any(|(t, p, ..)| t.starts_with("start") && p.x == start_x)
    );
}

#[test]
fn textbox_horizontal_scrollbar_drag_and_disabled_with_wrap() {
    let text = RwSignal::new(format!("start{}", "y".repeat(200)));
    let (mut app, id) = editor(text, |b| b.word_wrap(false).size(300.0, 120.0));
    let b = app.bounds_of(id);
    let x_of = |app: &TestHarness| texts(app)[0].1.x;
    assert!(texts(&app)[0].0.starts_with("start"));
    // Drag the thumb along the bottom track from the left to the right.
    app.drag(
        Point::new(b.x0 + 20.0, b.y1 - 5.0),
        Point::new(b.x1 - 20.0, b.y1 - 5.0),
    );
    assert!(
        !texts(&app)[0].0.contains("start"),
        "{:?}",
        app.drawn_texts()
    );

    let text = RwSignal::new("y ".repeat(100));
    let (mut app, id) = editor(text, |b| b.word_wrap(true).size(300.0, 120.0));
    let b = app.bounds_of(id);
    let before = x_of(&app);
    app.wheel_at_with_modifiers(b.center(), 0.0, -3.0, Modifiers::SHIFT);
    app.wheel_at(b.center(), -3.0, 0.0);
    assert_eq!(x_of(&app), before, "no horizontal scrolling while wrapping");
}

#[test]
fn textbox_vertical_scroll_follows_caret() {
    let text = RwSignal::new(
        (1..=30)
            .map(|i| format!("row{i}"))
            .collect::<Vec<_>>()
            .join("\n"),
    );
    let (mut app, id) = editor(text, |b| b.size(300.0, 100.0));
    focus(&mut app, id);
    app.press_key(Key::Char('a'), CTRL);
    app.press_key(Key::Right, NONE);
    assert!(app.drawn_texts().contains(&"row30"));
    app.press_key(Key::Enter, NONE);
    app.type_text("new");
    assert!(app.drawn_texts().contains(&"new"));
    assert!(!app.drawn_texts().contains(&"row1"));
}

#[test]
fn syntax_viewer_scrolls_horizontally_with_fixed_gutter() {
    let code = format!("<root>{}</root>\n<b/>", "x".repeat(200));
    let id_ref = NodeRef::new();
    let mut app = TestHarness::new(
        vstack((code_box(code)
            .language(syntax::XML)
            .highlight_placeholders(true)
            .size(300.0, 120.0)
            .bind_ref(id_ref.clone()),))
        .padding(4.0),
    );
    let id = id_ref.id().unwrap();
    let b = app.bounds_of(id);
    let gutter = find_text(&app, "  1").1;
    let root = find_text(&app, "<root>").1;

    app.wheel_at_with_modifiers(b.center(), 0.0, -3.0, Modifiers::SHIFT);
    assert!(
        !app.drawn_texts().contains(&"<root>"),
        "scrolled past `<root>`"
    );
    assert_eq!(find_text(&app, "  1").1, gutter, "gutter does not scroll");

    app.wheel_at(b.center(), 10.0, 0.0);
    assert_eq!(find_text(&app, "<root>").1, root);

    // Dragging the horizontal thumb to the far right reveals the closing tag.
    app.drag(
        Point::new(b.x0 + 60.0, b.y1 - 5.0),
        Point::new(b.x1 + 50.0, b.y1 - 5.0),
    );
    assert!(
        app.drawn_texts().contains(&"</root>"),
        "{:?}",
        app.drawn_texts()
    );
}

// ---------------------------------------------------------------------------
// Visual fixes reported by mdc-uap-requester
// ---------------------------------------------------------------------------

/// Each `DrawText` with the innermost clip active when it was recorded.
fn texts_with_clip(app: &TestHarness) -> Vec<(String, Option<Rect>)> {
    let mut stack: Vec<Rect> = Vec::new();
    let mut out = Vec::new();
    for c in app.commands() {
        match c {
            RenderCommand::PushClip(r) => stack.push(*r),
            RenderCommand::PopClip => {
                stack.pop();
            }
            RenderCommand::DrawText { text, .. } => out.push((text.clone(), stack.last().copied())),
            _ => {}
        }
    }
    out
}

/// Index of the gutter fill and of the outline stroke for the control at `b`.
fn gutter_and_border(app: &TestHarness, b: Rect) -> (usize, usize) {
    let cmds = app.commands();
    let gutter = cmds
        .iter()
        .position(|c| {
            matches!(c, RenderCommand::FillRoundedRect { rect, .. }
                if (rect.rect().x0 - (b.x0 + 1.0)).abs() < 1e-6 && rect.rect().width() < 70.0)
        })
        .expect("gutter is a rounded fill");
    assert!(
        !cmds
            .iter()
            .any(|c| matches!(c, RenderCommand::FillRect { rect, .. }
            if (rect.x0 - (b.x0 + 1.0)).abs() < 1e-6 && (rect.y0 - (b.y0 + 1.0)).abs() < 1e-6)),
        "no square fill in the top-left corner"
    );
    let border = cmds
        .iter()
        .position(
            |c| matches!(c, RenderCommand::StrokeRoundedRect { rect, .. } if rect.rect() == b),
        )
        .expect("outline stroke");
    (gutter, border)
}

#[test]
fn gutter_keeps_rounded_corners_and_border_paints_on_top() {
    let text = RwSignal::new("a\nb".to_owned());
    let (app, id) = coder(text, |b| b.line_numbers(true));
    let (g, border) = gutter_and_border(&app, app.bounds_of(id));
    assert!(g < border, "border stroked after the gutter");

    let vid_ref = NodeRef::new();
    let app = TestHarness::new(
        vstack((code_box("x\ny")
            .size(300.0, 100.0)
            .bind_ref(vid_ref.clone()),))
        .padding(4.0),
    );
    let vid = vid_ref.id().unwrap();
    let (g, border) = gutter_and_border(&app, app.bounds_of(vid));
    assert!(g < border, "border stroked after the gutter");
}

#[test]
fn scrolled_text_is_clipped_to_the_content_rect() {
    let body = (0..40)
        .map(|i| format!("line{i}-{}", "w".repeat(80)))
        .collect::<Vec<_>>()
        .join("\n");
    let text = RwSignal::new(body.clone());
    let (mut app, id) = coder(text, |b| b.line_numbers(true).size(300.0, 150.0));
    let b = app.bounds_of(id);
    app.wheel_at(b.center(), 0.0, -1.3);
    app.wheel_at_with_modifiers(b.center(), 0.0, -1.0, Modifiers::SHIFT);
    let rows: Vec<_> = texts_with_clip(&app)
        .into_iter()
        .filter(|(t, _)| t.contains('w'))
        .collect();
    assert!(!rows.is_empty());
    for (t, clip) in rows {
        let clip = clip.unwrap_or_else(|| panic!("{t:?} unclipped"));
        assert!(clip.y0 >= b.y0 + PAD_Y - 1e-6, "{clip:?} vs {b:?}");
        assert!(clip.y1 <= b.y1 - PAD_Y + 1e-6, "{clip:?} vs {b:?}");
        assert!(clip.x1 <= b.x1 - PAD_X + 1e-6, "{clip:?} vs {b:?}");
        assert!(
            clip.x0 >= b.x0 + 34.0,
            "text stays right of the gutter: {clip:?}"
        );
    }

    let vid_ref = NodeRef::new();
    let mut app = TestHarness::new(
        vstack((code_box(body).size(300.0, 150.0).bind_ref(vid_ref.clone()),)).padding(4.0),
    );
    let vid = vid_ref.id().unwrap();
    let b = app.bounds_of(vid);
    app.wheel_at(b.center(), 0.0, -1.3);
    for (t, clip) in texts_with_clip(&app) {
        let clip = clip.unwrap_or_else(|| panic!("{t:?} unclipped"));
        assert!(clip.y0 >= b.y0 + 8.0 - 1e-6 && clip.y1 <= b.y1 - 8.0 + 1e-6);
        if t.contains('w') {
            assert!(clip.x1 <= b.x1 - 10.0 + 1e-6 && clip.x0 >= b.x0 + 42.0);
        }
    }
}

#[test]
fn segmented_control_stretches_segments_across_its_bounds() {
    use sagui_widgets::segmented;
    let sel = RwSignal::new("A");
    let id_ref = NodeRef::new();
    let mut app = TestHarness::new(
        vstack((segmented(["A", "B", "C"], sel)
            .label(|s| s)
            .frame_width(360.0)
            .bind_ref(id_ref.clone()),))
        .padding(10.0),
    )
    .with_size(500.0, 200.0);
    let id = id_ref.id().unwrap();
    let b = app.bounds_of(id);
    assert!((b.width() - 360.0).abs() < 1e-6);
    // Far right of the pill is the last segment (not dead background).
    app.click_at(Point::new(b.x1 - 6.0, b.center().y));
    assert_eq!(sel.get(), "C");
    let sel_rect = app
        .commands()
        .iter()
        .rev()
        .find_map(|c| match c {
            RenderCommand::FillRoundedRect { rect, .. }
                if rect.rect().y0 > b.y0 + 1.0 && rect.rect() != b =>
            {
                Some(rect.rect())
            }
            _ => None,
        })
        .unwrap();
    assert!((sel_rect.x1 - (b.x1 - 2.0)).abs() < 1e-6, "{sel_rect:?}");
    assert!(
        (sel_rect.width() - 356.0 / 3.0).abs() < 1e-6,
        "even thirds: {sel_rect:?}"
    );
    // Labels are centered in their segment.
    let c = find_text(&app, "C").1;
    assert!(c.x > sel_rect.x0 + 40.0 && c.x < sel_rect.x1 - 40.0);
}

#[test]
fn button_and_text_inputs_share_default_height() {
    use sagui_widgets::{button, hstack, password_box, select, text_box};
    let (a_ref, b_ref, c_ref, d_ref) = (
        NodeRef::new(),
        NodeRef::new(),
        NodeRef::new(),
        NodeRef::new(),
    );
    let app = TestHarness::new(
        hstack((
            button("Send").bind_ref(a_ref.clone()),
            text_box(RwSignal::new(String::new())).bind_ref(b_ref.clone()),
            select(RwSignal::new(vec![0]), |n| *n)
                .format_label(|n| n.to_string())
                .bind_ref(c_ref.clone()),
            password_box(RwSignal::new(String::new())).bind_ref(d_ref.clone()),
        ))
        .spacing(8.0),
    )
    .with_size(900.0, 200.0);
    let a = a_ref.id().unwrap();
    let b = b_ref.id().unwrap();
    let c = c_ref.id().unwrap();
    let d = d_ref.id().unwrap();
    let h = app.bounds_of(a).height();
    for id in [b, c, d] {
        assert!(
            (app.bounds_of(id).height() - h).abs() < 1e-6,
            "{h} vs {:?}",
            app.bounds_of(id)
        );
    }
    let theme = sagui_core::style::Theme::sagui();
    assert!((h - f64::from(theme.metrics.control_height)).abs() < 1e-6);
}

#[test]
fn bold_label_is_measured_with_the_bold_font() {
    use sagui_widgets::{hstack, label};
    let (regular_ref, bold_ref, next_ref) = (NodeRef::new(), NodeRef::new(), NodeRef::new());
    let app = TestHarness::new(vstack((
        label("arg0 template")
            .font_size(14.0)
            .bind_ref(regular_ref.clone()),
        hstack((
            label("arg0 template")
                .bold()
                .font_size(14.0)
                .bind_ref(bold_ref.clone()),
            label("...").bind_ref(next_ref.clone()),
        ))
        .spacing(8.0),
    )));
    let regular = regular_ref.id().unwrap();
    let bold = bold_ref.id().unwrap();
    let next = next_ref.id().unwrap();
    let w_regular = app.bounds_of(regular).width();
    let w_bold = app.bounds_of(bold).width();
    assert!(w_bold > w_regular, "{w_bold} > {w_regular}");
    let gap = app.bounds_of(next).x0 - app.bounds_of(bold).x1;
    assert!((gap - 8.0).abs() < 1e-6);
}

#[test]
fn typed_text_is_painted_without_a_focus_change() {
    let text = RwSignal::new("ab".to_owned());
    let (mut app, id) = editor(text, |b| b.size(300.0, 120.0));
    focus(&mut app, id);
    app.press_key(Key::End, NONE);
    app.type_text("Z");
    assert_eq!(text.get(), "abZ");
    assert!(
        app.drawn_texts().contains(&"abZ"),
        "{:?}",
        app.drawn_texts()
    );
    app.type_text("\n");
    app.type_text("q");
    assert!(app.drawn_texts().contains(&"q"), "{:?}", app.drawn_texts());
    app.set_clipboard_text("PASTE");
    app.press_key(Key::Char('v'), CTRL);
    assert!(
        app.drawn_texts().contains(&"qPASTE"),
        "{:?}",
        app.drawn_texts()
    );
}

/// A widget whose painted text only updates in `measure` (like the pre-fix textbox).
#[test]
fn request_layout_from_event_remeasures_the_node() {
    use rustc_hash::FxHashSet;
    use sagui_core::geometry::BoxConstraints;
    use sagui_core::id::SignalId;
    use sagui_core::render::PaintCx;
    use sagui_core::tree::{Cx, NodeFlags, TreeLayoutCx, UiTree, View, Widget};

    struct MeasureOnly {
        pending: u32,
        shown: u32,
    }
    impl Widget for MeasureOnly {
        fn initial_flags(&self) -> NodeFlags {
            NodeFlags::FOCUSABLE
        }
        fn update_reactive(&mut self) -> (bool, FxHashSet<SignalId>) {
            (false, FxHashSet::default())
        }
        fn measure(
            &mut self,
            _cx: &mut TreeLayoutCx<'_>,
            _children: &[NodeId],
            _c: BoxConstraints,
        ) -> Size {
            self.shown = self.pending;
            Size::new(100.0, 30.0)
        }
        fn paint(&self, cx: &mut PaintCx<'_>, bounds: Rect, _state: NodeFlags) {
            cx.draw_text(
                format!("n={}", self.shown),
                bounds.origin(),
                12.0,
                Color::BLACK,
            );
        }
        fn event(
            &mut self,
            cx: &mut Cx<'_>,
            event: &sagui_core::event::Event,
            _bounds: Rect,
            _state: NodeFlags,
        ) -> sagui_core::event::Propagation {
            if let sagui_core::event::Event::TextInput(_) = event {
                self.pending += 1;
                cx.request_layout();
                return sagui_core::event::Propagation::Stop;
            }
            sagui_core::event::Propagation::Continue
        }
    }
    struct MeasureOnlyView;
    impl View for MeasureOnlyView {
        fn build(self, tree: &mut UiTree) -> NodeId {
            tree.insert_widget(
                MeasureOnly {
                    pending: 0,
                    shown: 0,
                },
                smallvec::SmallVec::new(),
            )
        }
    }

    let mut app = TestHarness::new(vstack((MeasureOnlyView,)).padding(4.0));
    app.press_key(Key::Tab, NONE);
    app.type_text("x");
    assert!(
        app.drawn_texts().contains(&"n=1"),
        "{:?}",
        app.drawn_texts()
    );
}

#[test]
fn tree_forwards_dpi_scale_to_the_text_measurer() {
    use sagui_core::tree::UiTree;
    #[derive(Clone)]
    struct DpiProbe(Rc<Cell<f64>>);
    impl TextMeasurer for DpiProbe {
        fn set_dpi_scale(&mut self, dpi_scale: f64) {
            self.0.set(dpi_scale);
        }
        fn measure_text(&self, text: &str, font_size: f64) -> Size {
            ApproximateTextMeasurer.measure_text(text, font_size)
        }
    }
    let seen = Rc::new(Cell::new(0.0));
    let mut tree = UiTree::new();
    tree.set_dpi_scale(1.5);
    tree.set_text_measurer(DpiProbe(seen.clone()));
    assert_eq!(
        seen.get(),
        1.5,
        "set_text_measurer passes the current scale"
    );
    tree.set_dpi_scale(1.25);
    assert_eq!(seen.get(), 1.25, "set_dpi_scale forwards to the measurer");
}

// ---------------------------------------------------------------------------
// Columns: tabs and wide characters
// ---------------------------------------------------------------------------

/// Like the approximate measurer in the monospace font, with CJK and emoji twice as wide.
#[derive(Clone, Copy)]
struct WideMeasurer;

fn wide_width(text: &str, font_size: f64) -> f64 {
    text.chars()
        .filter(|c| !('\u{300}'..'\u{370}').contains(c))
        .map(|c| if c >= '\u{2e80}' { 2.0 } else { 1.0 })
        .sum::<f64>()
        * font_size
        * 0.6
}

impl TextMeasurer for WideMeasurer {
    fn measure_text(&self, text: &str, font_size: f64) -> Size {
        Size::new(wide_width(text, font_size), font_size * 1.25)
    }
    fn measure_text_styled(&self, text: &str, font_size: f64, _font: &FontSpec) -> Size {
        self.measure_text(text, font_size)
    }
}

fn code_editor(content: &str, tab_width: Option<usize>) -> (TestHarness, NodeId, RwSignal<String>) {
    let text = RwSignal::new(String::new());
    let id_ref = NodeRef::new();
    let mut field = code_box(text).line_numbers(false).size(400.0, 120.0);
    if let Some(width) = tab_width {
        field = field.tab_width(width);
    }
    let mut app = TestHarness::new(vstack((field.bind_ref(id_ref.clone()),)).padding(10.0))
        .with_size(600.0, 400.0)
        .with_text_measurer(WideMeasurer);
    let id = id_ref.id().unwrap();
    // Written now, so the lines are built with this measurer.
    text.set(content.to_owned());
    app.pump_frame();
    (app, id, text)
}

/// The x of the caret after `presses` Right arrows from the start, in monospace columns.
fn caret_column(content: &str, tab_width: Option<usize>, presses: usize) -> f64 {
    let (mut app, id, _) = code_editor(content, tab_width);
    focus(&mut app, id);
    app.press_key(Key::Home, CTRL);
    for _ in 0..presses {
        app.press_key(Key::Right, NONE);
    }
    let b = app.bounds_of(id);
    (carets(&app)[0].x0 - b.x0 - PAD_X) / MONO_W
}

#[test]
fn code_tabs_advance_to_the_next_tab_stop() {
    let close = |got: f64, want: f64| assert!((got - want).abs() < 1e-6, "{got} != {want}");
    close(caret_column("\ta", None, 1), 4.0);
    close(caret_column("ab\tc", None, 3), 4.0);
    close(caret_column("abcd\te", None, 5), 8.0);
    close(caret_column("a\t\tb", None, 3), 8.0);
    close(caret_column("a\tb", Some(8), 2), 8.0);
    close(caret_column("a\tb", Some(2), 3), 3.0);
}

#[test]
fn code_wide_characters_keep_caret_selection_and_tokens_in_place() {
    let close = |got: f64, want: f64| assert!((got - want).abs() < 1e-6, "{got} != {want}");
    close(caret_column("漢字ab", None, 2), 4.0);
    close(caret_column("a😀b", None, 2), 3.0);
    close(caret_column("e\u{301}x", None, 1), 1.0);

    // Tokens and text after a wide character or a tab are drawn where the caret goes.
    let (mut app, id, text) = code_editor("漢\tz = 1", None);
    let b = app.bounds_of(id);
    let z = texts(&app)
        .into_iter()
        .find(|(t, ..)| t.starts_with('z'))
        .unwrap_or_else(|| panic!("{:?}", app.drawn_texts()));
    close((z.1.x - b.x0 - PAD_X) / MONO_W, 4.0);
    assert!(app.drawn_texts().iter().all(|t| !t.contains('\t')));

    // Clicking on the drawn `z` puts the caret before it.
    focus(&mut app, id);
    app.click_at(Point::new(z.1.x + 1.0, z.1.y + 4.0));
    app.type_text("|");
    assert_eq!(text.get(), "漢\t|z = 1");

    // A selection covers the same offsets.
    app.press_key(Key::Home, NONE);
    app.press_key(Key::Right, SHIFT);
    app.press_key(Key::Right, SHIFT);
    let selection = app
        .commands()
        .iter()
        .find_map(|c| match c {
            RenderCommand::FillRect { rect, .. }
                if (rect.x0 - b.x0 - PAD_X).abs() < 1e-6 && rect.width() > 2.0 =>
            {
                Some(*rect)
            }
            _ => None,
        })
        .expect("selection");
    close(selection.width() / MONO_W, 4.0);
}

#[test]
fn prose_tabs_advance_to_tab_stops_and_word_wrap() {
    let text = RwSignal::new("a\tb".to_owned());
    let (mut app, id) = editor(text, |b| b);
    let b = app.bounds_of(id);
    focus(&mut app, id);
    app.press_key(Key::Home, CTRL);
    app.press_key(Key::Right, NONE);
    app.press_key(Key::Right, NONE);
    let column = (carets(&app)[0].x0 - b.x0 - PAD_X) / PROP_W;
    assert!((column - 4.0).abs() < 1e-6, "{column}");
}

/// Redo is in the context menu, after Undo.
#[test]
fn context_menu_has_redo() {
    let text = RwSignal::new("a".to_owned());
    let (mut app, id) = editor(text, |b| b);
    focus(&mut app, id);
    app.type_text("b");
    app.press_key(Key::Char('z'), CTRL);
    assert_eq!(text.get(), "a");
    let b = app.bounds_of(id);
    app.right_click_at(Point::new(b.x0 + PAD_X, b.y0 + PAD_Y + 4.0));
    let redo = find_text(&app, "Redo").1;
    assert!(redo.y > find_text(&app, "Undo").1.y);
    app.click_at(Point::new(redo.x + 2.0, redo.y + 4.0));
    assert_eq!(text.get(), "ab");
}

// ---------------------------------------------------------------------------
// The code box: shown text and languages
// ---------------------------------------------------------------------------

use sagui_widgets::syntax::{Language, LineState, Token, TokenKind};

thread_local! {
    /// The lines the counting language was asked to highlight.
    static ASKED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// `%` alone on a line opens or closes a block of comments.
fn counting(line: &str, state: LineState, out: &mut Vec<Token>) -> LineState {
    ASKED.with(|asked| asked.borrow_mut().push(line.to_owned()));
    let next = if line == "%" {
        LineState(state.0 ^ 1)
    } else {
        state
    };
    if state.0 == 1 || line == "%" {
        out.push(Token::new(0..line.len(), TokenKind::Comment));
    }
    next
}

const COUNTING: Language = Language::new("counting", counting);

fn asked() -> Vec<String> {
    ASKED.with(|asked| std::mem::take(&mut *asked.borrow_mut()))
}

#[test]
fn code_box_highlights_the_edited_lines_and_on_until_the_state_is_the_same() {
    let text = RwSignal::new("a\nb\nc\nd".to_owned());
    let (mut app, id) = coder(text, |b| b.language(COUNTING));
    focus(&mut app, id);
    assert_eq!(asked(), ["a", "b", "c", "d"]);
    let plain = find_text(&app, "c").2;

    app.press_key(Key::Home, CTRL);
    app.type_text("x");
    assert_eq!(asked(), ["xa"], "one line");

    // Opening a block of comments changes every line below it.
    app.press_key(Key::Backspace, NONE);
    app.press_key(Key::Delete, NONE);
    asked();
    app.type_text("%");
    assert_eq!(asked(), ["%", "b", "c", "d"]);
    assert_ne!(find_text(&app, "c").2, plain);

    // Writing the same text again, or the same language, asks for nothing.
    text.set(text.get_untracked());
    app.pump_frame();
    assert_eq!(asked(), Vec::<String>::new());

    // A write by the application that adds a line highlights only that.
    text.set(format!("{}\ne", text.get_untracked()));
    app.pump_frame();
    assert_eq!(asked(), ["d", "e"]);
}

#[test]
fn code_box_takes_a_language_from_a_signal() {
    let language = RwSignal::new(syntax::PLAIN);
    let (mut app, _) = coder(RwSignal::new("a\nb".to_owned()), |b| {
        b.language(move || language.get())
    });
    asked();
    language.set(COUNTING);
    app.pump_frame();
    assert_eq!(asked(), ["a", "b"]);
    language.set(COUNTING);
    app.pump_frame();
    assert_eq!(asked(), Vec::<String>::new(), "the same language");
}

#[test]
fn code_box_survives_any_token_a_language_reports() {
    fn hostile(line: &str, state: LineState, out: &mut Vec<Token>) -> LineState {
        out.push(Token::new(1..2, TokenKind::Keyword));
        let mut backwards = Token::new(0..0, TokenKind::Number);
        backwards.start = usize::MAX;
        out.push(backwards);
        out.push(Token::new(0..usize::MAX, TokenKind::Comment));
        out.push(Token::new(line.len()..line.len() + 9, TokenKind::Number));
        LineState(state.0.wrapping_add(1))
    }
    let text = RwSignal::new("é漢x\n\ny".to_owned());
    let (mut app, id) = coder(text, |b| b.language(Language::new("hostile", hostile)));
    focus(&mut app, id);
    app.press_key(Key::Home, CTRL);
    app.type_text("z");
    assert!(
        app.drawn_texts().contains(&"zé漢x"),
        "{:?}",
        app.drawn_texts()
    );
}

#[test]
fn code_box_colours_placeholders_only_when_asked() {
    let text = "a {{b}}";
    let app = TestHarness::new(code_box(text).language(syntax::JSON));
    assert!(!app.drawn_texts().contains(&"{{b}}"));
    let app = TestHarness::new(code_box(text).highlight_placeholders(true));
    assert!(
        app.drawn_texts().contains(&"{{b}}"),
        "{:?}",
        app.drawn_texts()
    );
}

#[test]
fn code_box_shows_a_text_without_a_signal_to_write() {
    let id_ref = NodeRef::new();
    let mut app = TestHarness::new(
        vstack((code_box("one\r\ntwo\n")
            .read_only(false)
            .bind_ref(id_ref.clone()),))
        .padding(10.0),
    )
    .with_size(600.0, 400.0);
    let id = id_ref.id().unwrap();
    assert!(app.drawn_texts().contains(&"one"));
    assert!(
        !app.drawn_texts().iter().any(|t| t.trim() == "3"),
        "no empty line after the last line break"
    );
    focus(&mut app, id);
    assert!(carets(&app).is_empty(), "read-only");
    app.type_text("x");
    app.press_key(Key::Enter, NONE);
    // The caret starts at the top.
    app.press_key(Key::End, SHIFT);
    app.press_key(Key::Char('c'), CTRL);
    assert_eq!(app.clipboard_text().as_deref(), Some("one"));
    app.press_key(Key::Char('a'), CTRL);
    app.press_key(Key::Char('c'), CTRL);
    assert_eq!(app.clipboard_text().as_deref(), Some("one\ntwo"));
}

#[test]
fn code_box_computes_a_shown_text_only_when_what_it_reads_changes() {
    let count = RwSignal::new(1);
    let other = RwSignal::new(0);
    let runs = Rc::new(Cell::new(0));
    let seen = runs.clone();
    let handle = sagui_widgets::text_handle();
    let mut app = TestHarness::new(
        code_box(move || {
            seen.set(seen.get() + 1);
            format!("alpha\nvalue {}", count.get().min(5))
        })
        .language(COUNTING)
        .text_handle(handle),
    );
    assert_eq!(runs.get(), 1);
    asked();
    other.set(1);
    handle.select(6..11);
    app.pump_frame();
    assert_eq!(runs.get(), 1);
    assert_eq!(handle.selection(), 6..11);

    count.set(7);
    app.pump_frame();
    assert_eq!(runs.get(), 2);
    assert_eq!(asked(), ["value 5"]);
    assert_eq!(handle.selection(), 6..11, "the selection stays");

    count.set(9);
    app.pump_frame();
    assert_eq!(runs.get(), 3);
    assert_eq!(asked(), Vec::<String>::new(), "an equal result");

    handle.replace_all("gone");
    handle.insert("x");
    app.pump_frame();
    assert!(app.drawn_texts().contains(&"alpha"));
}
