//! Values of `details` cut to one line, and copying a view value.
#![cfg(feature = "headless")]

use sagui::{headless::TestApp, prelude::*};
use sagui_core::render::{RenderCommand, TextMeasurer};
use sagui_core::style::FontSpec;

const KEY: &str = "9f2c41d7a0b35e6812c4f7d9a1b0e3c5d8f60214b7a9c3e1f5d2087a6b4c9e10";

fn long_key() -> impl View {
    col![
        details().item(
            detail("Key", KEY)
                .monospace()
                .trimming(TextTrimming::MiddleEllipsis)
        )
    ]
}

#[test]
fn a_cut_value_stays_on_one_line_and_copies_the_whole_text() {
    let mut ui = TestApp::builder().size(360, 200).mount(long_key);
    ui.expect_no_overflow();
    ui.assert_accessible();
    let drawn = ui.drawn_texts().join("\n");
    assert!(drawn.contains("...") && !drawn.contains(KEY), "{drawn}");
    ui.by_text(KEY).click();
    assert_eq!(ui.clipboard_text().as_deref(), Some(KEY));
    ui.set_clipboard_text("");
    ui.press_key(Key::Tab, Modifiers::empty());
    ui.press_key(Key::Char('c'), Modifiers::CTRL);
    assert_eq!(ui.clipboard_text().as_deref(), Some(KEY));
}

#[test]
fn a_cut_value_that_fits_is_shown_whole() {
    let ui = TestApp::builder().size(1200, 200).mount(long_key);
    assert!(ui.drawn_texts().contains(&KEY));
}

#[test]
fn a_view_value_copies_the_text_it_was_given() {
    let mut ui = TestApp::builder().size(500, 200).mount(|| {
        col![details().item(detail_view("State", badge("Online")).copy_text("online since May"))]
    });
    ui.assert_accessible();
    ui.press_key(Key::Tab, Modifiers::empty());
    ui.press_key(Key::Enter, Modifiers::empty());
    assert_eq!(ui.clipboard_text().as_deref(), Some("online since May"));
}

/// A monospace face that stands high in a short line, as Consolas can.
struct HighMono;

impl TextMeasurer for HighMono {
    fn measure_text(&self, text: &str, _: f64) -> Size {
        Size::new(text.chars().count() as f64 * 8.0, 20.0)
    }
    fn measure_text_styled(&self, text: &str, size: f64, font: &FontSpec) -> Size {
        let measured = self.measure_text(text, size);
        match font.family {
            FontFamily::Monospace => Size::new(measured.width, 16.0),
            _ => measured,
        }
    }
    fn baseline(&self, _: f64, font: &FontSpec) -> Option<f64> {
        Some(match font.family {
            FontFamily::Monospace => 9.0,
            _ => 16.0,
        })
    }
}

#[test]
fn names_and_values_share_a_baseline_and_a_left_edge() {
    let ui = TestApp::builder()
        .size(500, 300)
        .text_measurer(HighMono)
        .mount(|| {
            col![
                details()
                    .item(detail("Plain", "one"))
                    .item(detail("Fixed", "two").monospace())
                    .item(
                        detail("Cut", "three")
                            .monospace()
                            .trimming(TextTrimming::MiddleEllipsis)
                    )
            ]
        });
    let at = |wanted: &str| {
        ui.commands()
            .iter()
            .find_map(|command| match command {
                RenderCommand::DrawText {
                    text, origin, font, ..
                } if text == wanted => {
                    let below = HighMono.baseline(14.0, font).unwrap();
                    Some((origin.x, origin.y + below))
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("{wanted} is not drawn"))
    };
    for (name, value) in [("Plain", "one"), ("Fixed", "two"), ("Cut", "three")] {
        assert_eq!(at(name).1, at(value).1, "{name}");
    }
    assert_eq!(at("one").0, at("two").0);
    assert_eq!(at("one").0, at("three").0);
}

#[test]
fn a_row_that_lines_up_controls_stands_another_face_on_the_same_line() {
    let ui = TestApp::builder()
        .size(500, 100)
        .text_measurer(HighMono)
        .mount(|| row![text("name").monospace(), button("go")].align_controls());
    let baseline = |wanted: &str| {
        ui.commands()
            .iter()
            .find_map(|command| match command {
                RenderCommand::DrawText {
                    text, origin, font, ..
                } if text == wanted => Some(origin.y + HighMono.baseline(14.0, font).unwrap()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{wanted} is not drawn"))
    };
    assert_eq!(baseline("name"), baseline("go"));
}
