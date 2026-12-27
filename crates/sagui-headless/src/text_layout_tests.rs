//! Tests for `TextBlock` / `Label` wrapping, trimming, alignment and decorations with a
//! font whose glyph advances differ (the default approximate measurer is fixed-advance).

use super::*;
use sagui_core::reactive::RwSignal;
use sagui_core::render::TextMeasurer;
use sagui_core::style::FontSpec;
use sagui_widgets::{
    TextAlignment, TextBlock, TextTrimming, TextWrapping, access_text, label, text_block, vstack,
};
use std::cell::Cell;
use std::rc::Rc;

const FONT: f64 = 10.0;
const LOREM: &str = "The little village will still fill its hills with millions of lilies, \
                     MAMMOTH WOMBATS and simple illustrations until the final winter night falls";

/// Proportional advances at font size 10: narrow 3px, wide 10px, everything else 6px.
fn width(text: &str) -> f64 {
    text.chars()
        .map(|c| match c {
            'i' | 'l' | 't' | 'f' | '.' | ',' | ' ' => 3.0,
            'M' | 'W' | 'm' | 'w' => 10.0,
            _ => 6.0,
        })
        .sum()
}

/// Proportional measurer counting the chars it is asked to measure.
#[derive(Clone, Default)]
struct Proportional(Rc<Cell<usize>>);

impl TextMeasurer for Proportional {
    fn measure_text(&self, text: &str, font_size: f64) -> Size {
        self.0.set(self.0.get() + text.chars().count());
        Size::new(width(text) * font_size / FONT, font_size * 1.25)
    }
    fn measure_text_styled(&self, text: &str, font_size: f64, _font: &FontSpec) -> Size {
        self.measure_text(text, font_size)
    }
}

fn show(view: impl View, w: f64) -> TestHarness {
    TestHarness::new(view)
        .with_size(w, 2000.0)
        .with_text_measurer(Proportional::default())
}

fn block(text: &str) -> TextBlock {
    text_block(text.to_owned()).font_size(FONT)
}

fn lines(view: impl View, w: f64) -> Vec<String> {
    show(view, w)
        .drawn_texts()
        .iter()
        .map(|s| s.to_string())
        .collect()
}

fn wrapped(text: &str, w: f64, wrapping: TextWrapping) -> Vec<String> {
    lines(block(text).wrapping(wrapping), w)
}

/// `(text, x)` of every drawn line.
fn origins(app: &TestHarness) -> Vec<(String, f64)> {
    app.commands()
        .iter()
        .filter_map(|c| match c {
            RenderCommand::DrawText { text, origin, .. } => Some((text.clone(), origin.x)),
            _ => None,
        })
        .collect()
}

/// `(x0, x1)` of every drawn line segment.
fn strokes(app: &TestHarness) -> Vec<(f64, f64)> {
    app.commands()
        .iter()
        .filter_map(|c| match c {
            RenderCommand::DrawLine { p0, p1, .. } => Some((p0.x, p1.x)),
            _ => None,
        })
        .collect()
}

#[test]
fn wrapping_fills_the_available_width_without_exceeding_it() {
    for w in [80.0, 137.0, 200.0, 333.0] {
        for wrapping in [TextWrapping::Wrap, TextWrapping::WrapWithOverflow] {
            let got = wrapped(LOREM, w, wrapping);
            assert_eq!(got.join(" "), LOREM, "no text lost at {w}");
            for pair in got.windows(2) {
                let next = pair[1].split(' ').next().unwrap();
                assert!(width(&pair[0]) <= w, "{:?} exceeds {w}", pair[0]);
                assert!(
                    width(&format!("{} {next}", pair[0])) > w,
                    "{next:?} still fits after {:?} in {w}",
                    pair[0]
                );
            }
            assert!(width(got.last().unwrap()) <= w);
        }
    }
}

#[test]
fn text_is_not_rewrapped_at_its_own_desired_width() {
    let text = "until the final winter";
    assert_eq!(wrapped(text, width(text), TextWrapping::Wrap), [text]);
}

#[test]
fn explicit_newlines_and_blank_lines_are_kept() {
    let got = wrapped("one two\n\nthree  four\nfive", 400.0, TextWrapping::Wrap);
    assert_eq!(got, ["one two", "", "three  four", "five"]);
}

#[test]
fn long_words_break_to_the_measured_width() {
    let word = "illicitMMWWillicitabcdefghillicit";
    let got = wrapped(word, 40.0, TextWrapping::Wrap);
    assert_eq!(got.concat(), word);
    let pieces: Vec<_> = got.iter().filter(|l| !l.is_empty()).collect();
    assert!(pieces.len() > 1);
    for pair in pieces.windows(2) {
        assert!(width(pair[0]) <= 40.0, "{:?} exceeds 40", pair[0]);
        let next = pair[1].chars().next().unwrap();
        assert!(width(&format!("{}{next}", pair[0])) > 40.0, "{pair:?}");
    }

    // Narrower than any glyph: still progresses one char at a time, on char boundaries.
    let got = wrapped("éçM", 1.0, TextWrapping::Wrap);
    assert_eq!(got.concat(), "éçM");
    assert!(got.iter().all(|l| l.chars().count() <= 1), "{got:?}");
}

#[test]
fn wrap_with_overflow_keeps_long_words_whole() {
    let got = wrapped("MMMMMMMM is it", 40.0, TextWrapping::WrapWithOverflow);
    assert_eq!(got, ["MMMMMMMM", "is it"]);
}

#[test]
fn character_ellipsis_uses_the_measured_width() {
    for text in ["illilliillilliillilliilli", "MMMMMMMMMMMMMM", LOREM] {
        let trimmed = block(text).trimming(TextTrimming::CharacterEllipsis);
        let got = lines(trimmed, 60.0).remove(0);
        let kept = got.strip_suffix("...").expect("ellipsized");
        assert!(text.starts_with(kept) && width(&got) <= 60.0, "{got:?}");
        let next = text[kept.len()..].chars().next().unwrap();
        assert!(width(&format!("{kept}{next}...")) > 60.0, "{got:?}");
    }
    // Narrow glyphs that fit are left alone, although ten "M"s would not.
    let trimmed = block("illillilli").trimming(TextTrimming::CharacterEllipsis);
    assert_eq!(lines(trimmed, 30.0), ["illillilli"]);
}

#[test]
fn word_ellipsis_cuts_at_a_word_and_tiny_widths_keep_dots() {
    let trim = |w| {
        let view = block("little lilies MMMMMM").trimming(TextTrimming::WordEllipsis);
        lines(view, w).remove(0)
    };
    assert_eq!(trim(65.0), "little lilies...");
    assert_eq!(trim(7.0), "..");
    assert_eq!(trim(1.0), ".");
}

#[test]
fn label_trimming_uses_the_width_of_the_kept_prefix() {
    // Wide prefix + narrow tail: an average advance keeps too many chars.
    let text = "MMMMMMMMMMillillillillillillilli";
    let view = label(text)
        .font_size(FONT)
        .trimming(TextTrimming::CharacterEllipsis)
        .frame_size(60.0, 20.0);
    assert_eq!(lines(view, 200.0), ["MMMMM..."]);
}

#[test]
fn label_trimming_follows_resizes_and_live_trimming_changes() {
    let trimming = RwSignal::new(TextTrimming::None);
    let mut app = show(label("MMMMMMMMMM").font_size(FONT).trimming(trimming), 60.0);
    assert_eq!(app.drawn_texts(), ["MMMMMMMMMM"]);
    trimming.set(TextTrimming::CharacterEllipsis);
    app.pump_frame();
    assert_eq!(app.drawn_texts(), ["MMMMM..."]);
    let app = app.with_size(40.0, 50.0);
    assert_eq!(app.drawn_texts(), ["MMM..."]);
    let app = app.with_size(100.0, 50.0);
    assert_eq!(app.drawn_texts(), ["MMMMMMMMMM"]);
}

#[test]
fn center_and_right_alignment_use_the_measured_line_width() {
    for (alignment, factor) in [(TextAlignment::Center, 0.5), (TextAlignment::Right, 1.0)] {
        let view = block("illicit\nMAMMOTH WOMBAT")
            .alignment(alignment)
            .frame_size(200.0, 60.0);
        let app = show(vstack((view,)), 400.0);
        let drawn = origins(&app);
        assert_eq!(drawn.len(), 2);
        for (text, x) in drawn {
            let want = (200.0 - width(&text)) * factor;
            assert!((x - want).abs() < 0.01, "{text:?} at {x}, want {want}");
        }
    }
}

#[test]
fn decorations_span_the_measured_text() {
    let view = block("illicit")
        .alignment(TextAlignment::Right)
        .underline(true)
        .strikethrough(true)
        .frame_size(200.0, 60.0);
    let x = 200.0 - width("illicit");
    assert_eq!(
        strokes(&show(vstack((view,)), 400.0)),
        [(x, 200.0), (x, 200.0)]
    );

    // The mnemonic underline sits exactly under its own glyph.
    let view = access_text("il_Mi").font_size(FONT);
    assert_eq!(strokes(&show(view, 400.0)), [(6.0, 16.0)]);
}

#[test]
fn wrapping_long_text_measures_linearly() {
    let chars_measured = |text: String| {
        let counter = Proportional::default();
        let _app = TestHarness::new(block(&text).wrapping(TextWrapping::Wrap))
            .with_size(300.0, 500.0)
            .with_text_measurer(counter.clone());
        counter.0.get() as f64 / text.chars().count() as f64
    };
    // Chars measured per char of text stay bounded (quadratic would be thousands).
    for text in [
        format!("{LOREM} ").repeat(100),
        "illicitM".repeat(2000),
        "漢字かな。".repeat(2000),
        "src/widgets/text.rs/".repeat(500),
    ] {
        let ratio = chars_measured(text);
        assert!(ratio < 15.0, "measured {ratio} chars per char");
    }
}
