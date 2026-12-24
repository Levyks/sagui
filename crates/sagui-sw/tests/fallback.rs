//! Characters the chosen face lacks are drawn from a system file.
use sagui_core::color::Color;
use sagui_core::geometry::Point;
use sagui_core::render::{RenderCommand, RenderList, Renderer, TextMeasurer};
use sagui_core::style::{FontSpec, FontWeight};
use sagui_sw::{SoftwareRenderer, load_default_system_font};
use std::path::Path;

const W: usize = 240;
const H: usize = 60;

/// The files are the machine's own, so a test without them has nothing to see.
fn missing(files: &[&str]) -> bool {
    let absent = !cfg!(windows)
        || files
            .iter()
            .any(|f| !Path::new(r"C:\Windows\Fonts").join(f).exists());
    if absent {
        eprintln!("skipped: needs the Windows fonts {files:?}");
    }
    absent
}

fn renderer() -> SoftwareRenderer {
    SoftwareRenderer::default()
}

fn draw(renderer: &mut SoftwareRenderer, text: &str, weight: FontWeight) -> Vec<u8> {
    let mut list = RenderList::new();
    list.push(RenderCommand::DrawText {
        text: text.to_owned(),
        origin: Point::new(4., 8.),
        font_size: 24.,
        font: FontSpec {
            weight,
            ..Default::default()
        },
        color: Color::BLACK,
    });
    renderer.begin_frame(240, 60, 1., Color::WHITE);
    renderer.replay(&list);
    renderer.pixmap().data().to_vec()
}

fn ink(pixels: &[u8]) -> u64 {
    pixels.chunks(4).map(|p| 255 - u64::from(p[0])).sum()
}

fn width(renderer: &SoftwareRenderer, text: &str) -> f64 {
    renderer.text_measurer().measure_text(text, 24.0).width
}

#[test]
fn chinese_japanese_korean_and_emoji_are_not_boxes() {
    if missing(&[
        "msyh.ttc",
        "YuGothR.ttc",
        "malgun.ttf",
        "seguisym.ttf",
        "LeelawUI.ttf",
    ]) {
        return;
    }
    let mut sw = renderer();
    // Two boxes would be the same pixels.
    for (a, b) in [
        ("设", "置"),
        ("キ", "ル"),
        ("설", "정"),
        ("😀", "🚀"),
        ("ก", "ข"),
    ] {
        let first = draw(&mut sw, a, FontWeight::Normal);
        assert_ne!(first, draw(&mut sw, b, FontWeight::Normal), "{a} {b}");
    }
}

#[test]
fn a_bold_heading_is_heavier_than_body_text() {
    if missing(&["msyh.ttc"]) {
        return;
    }
    let mut sw = renderer();
    let regular = ink(&draw(&mut sw, "设置取消", FontWeight::Normal));
    let semibold = ink(&draw(&mut sw, "设置取消", FontWeight::Semibold));
    let bold = ink(&draw(&mut sw, "设置取消", FontWeight::Bold));
    assert!(
        semibold > regular * 21 / 20 && bold > semibold,
        "{regular} {semibold} {bold}"
    );
}

#[test]
fn joiners_and_selectors_take_no_room_and_draw_nothing() {
    let mut sw = renderer();
    let hidden = "a\u{200D}\u{FE0F}\u{200B}\u{AD}b";
    assert_eq!(width(&sw, hidden), width(&sw, "ab"));
    assert_eq!(
        draw(&mut sw, hidden, FontWeight::Normal),
        draw(&mut sw, "ab", FontWeight::Normal)
    );
}

#[test]
fn a_line_keeps_the_height_of_the_chosen_face() {
    let sw = renderer();
    let height = |t: &str| sw.text_measurer().measure_text(t, 24.0).height;
    assert_eq!(height("设置 😀 설"), height("Ag"));
}

#[test]
fn a_language_change_is_measured_and_drawn_again() {
    if missing(&["msyh.ttc", "YuGothR.ttc"]) {
        return;
    }
    let mut sw = renderer();
    sw.set_language_tag(Some("zh-CN"));
    let chinese = draw(&mut sw, "直角骨", FontWeight::Normal);
    // A measurer handed out earlier follows the renderer, and the other way.
    let mut measurer = sw.text_measurer();
    measurer.set_language_tag(Some("ja-JP"));
    assert_ne!(chinese, draw(&mut sw, "直角骨", FontWeight::Normal));
}

#[test]
fn a_pinned_face_never_borrows() {
    let Some(face) = load_default_system_font() else {
        eprintln!("skipped: no system font");
        return;
    };
    let mut pinned = SoftwareRenderer::pinned(face);
    assert_eq!(
        draw(&mut pinned, "设", FontWeight::Normal),
        draw(&mut pinned, "置", FontWeight::Normal)
    );
}

/// Damage is what was measured, so ink outside the line box could be left
/// behind or cut off.
#[test]
fn borrowed_glyphs_stay_inside_the_line_box() {
    for scale in [1.0, 1.25, 1.5] {
        for size in [11.0_f64, 14.0, 24.0] {
            let mut sw = renderer();
            let font = FontSpec {
                weight: FontWeight::Bold,
                ..Default::default()
            };
            let text = "设置鬱ぽ설뷁😀🚀✅ที่ผู้ฐู";
            let line = sw.text_measurer().measure_text_styled(text, size, &font);
            let mut list = RenderList::new();
            list.push(RenderCommand::DrawText {
                text: text.to_owned(),
                origin: Point::new(4., 20.),
                font_size: size,
                font,
                color: Color::BLACK,
            });
            sw.begin_frame(600, 120, scale, Color::WHITE);
            sw.replay(&list);
            let inked: Vec<usize> = sw
                .pixmap()
                .data()
                .chunks(600 * 4)
                .enumerate()
                .filter(|(_, row)| ink(row) > 0)
                .map(|(y, _)| y)
                .collect();
            let (top, bottom) = (inked[0] as f64, *inked.last().unwrap() as f64 + 1.);
            let box_top = (20. * scale).floor() - 1.;
            let box_bottom = ((20. + line.height) * scale).ceil() + 1.;
            assert!(
                top >= box_top && bottom <= box_bottom,
                "{size} at {scale}: ink {top}..{bottom}, box {box_top}..{box_bottom}"
            );
        }
    }
}
