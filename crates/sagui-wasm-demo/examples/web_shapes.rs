//! Every drawing command on one canvas, to compare the renderers' pictures.

#![allow(linker_messages)]

use sagui::core::color::{Brush, GradientStop, StrokeLineCap, StrokeLineJoin, StrokeStyle};
use sagui::core::geometry::{Point, Rect, RoundedRect};
use sagui::core::render::{FillRule, ImageData, PaintCx, PathGeometry};
use sagui::prelude::*;

fn star(x: f64, y: f64) -> PathGeometry {
    let at = |dx, dy| Point::new(x + dx, y + dy);
    PathGeometry::new()
        .move_to(at(30., 0.))
        .line_to(at(48., 56.))
        .line_to(at(0., 21.))
        .line_to(at(60., 21.))
        .line_to(at(12., 56.))
        .close()
}

fn shapes(cx: &mut PaintCx<'_>, b: Rect) {
    let at = |x: f64, y: f64| Point::new(b.x0 + x, b.y0 + y);
    let area = |x: f64, y: f64, w: f64, h: f64| Rect::from_origin_size(at(x, y), (w, h));
    let ink = Color::rgb(30, 40, 60);
    let blue = Color::rgb(60, 110, 230);
    let glass = Color::rgba(230, 80, 60, 128);
    cx.fill_rect(area(10., 10., 60., 40.), blue);
    cx.stroke_rect(area(80., 10., 60., 40.), ink, 1.);
    cx.stroke_rect(area(150., 10., 60., 40.), ink, 6.);
    cx.fill_rounded_rect(RoundedRect::from_rect(area(220., 10., 60., 40.), 12.), blue);
    cx.stroke_rounded_rect(
        RoundedRect::from_rect(area(290., 10., 60., 40.), 12.),
        ink,
        1.,
    );
    cx.stroke_rounded_rect(
        RoundedRect::from_rect(area(360., 10., 60., 40.), 12.),
        ink,
        5.,
    );
    cx.fill_rect(area(30., 30., 60., 40.), glass);
    cx.draw_line(at(10., 90.), at(130., 110.), ink, 1.);
    cx.draw_line(at(10., 105.), at(130., 125.), blue, 8.);
    cx.fill_circle(at(170., 105.), 24., glass);
    cx.stroke_circle(at(230., 105.), 24., ink, 3.);
    cx.fill_path(star(b.x0 + 270., b.y0 + 80.), blue);
    cx.fill_path(
        star(b.x0 + 340., b.y0 + 80.).fill_rule(FillRule::EvenOdd),
        blue,
    );
    let zigzag = |y: f64| {
        PathGeometry::new()
            .move_to(at(10., y))
            .line_to(at(40., y + 30.))
            .quad_to(at(70., y - 20.), at(100., y + 30.))
            .cubic_to(at(120., y - 10.), at(140., y + 50.), at(170., y))
    };
    cx.stroke_path(zigzag(150.), ink, StrokeStyle::dashed(3., [9., 4., 2.]));
    let mut round = StrokeStyle::solid(10.);
    round.cap = StrokeLineCap::Round;
    round.join = StrokeLineJoin::Round;
    cx.stroke_path(zigzag(200.), glass, round);
    let mut square = StrokeStyle::solid(8.);
    square.cap = StrokeLineCap::Square;
    square.join = StrokeLineJoin::Bevel;
    cx.stroke_path(zigzag(250.), blue, square);
    let stops = vec![
        GradientStop::new(0., Color::rgb(255, 210, 0)),
        GradientStop::new(0.5, Color::rgba(230, 40, 120, 180)),
        GradientStop::new(1., Color::rgb(40, 40, 200)),
    ];
    cx.fill_rounded_rect(
        RoundedRect::from_rect(area(200., 150., 100., 70.), 8.),
        Brush::linear(at(200., 150.), at(300., 220.), stops.clone()),
    );
    cx.fill_rect(
        area(310., 150., 100., 70.),
        Brush::radial(at(360., 185.), 50., stops.clone()),
    );
    let pixels: Vec<u8> = (0..16u32)
        .flat_map(|i| {
            let on = (i + i / 4) % 2 == 0;
            [
                if on { 0 } else { 255 },
                (i * 16) as u8,
                120,
                if i < 4 { 100 } else { 255 },
            ]
        })
        .collect();
    cx.draw_image(
        area(200., 235., 64., 64.),
        ImageData::from_rgba(4, 4, pixels),
    );
    cx.with_clip(area(280., 235., 60., 40.), |cx| {
        cx.with_clip(area(300., 250., 80., 60.), |cx| {
            cx.fill_rect(area(270., 225., 140., 90.), ink);
        });
        cx.stroke_circle(at(300., 250.), 30., glass, 8.);
    });
    cx.draw_text("Clipped text", at(350., 240.), 14., ink);
    cx.with_clip(area(350., 260., 40., 14.), |cx| {
        cx.draw_text("Clipped text", at(350., 260.), 14., ink);
    });
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn start(font: &[u8]) {
    let mut app = App::new().title("Shapes").size(440.0, 320.0);
    if !font.is_empty() {
        app = app.font_bytes(std::sync::Arc::<[u8]>::from(font));
    }
    app.run(|| custom_paint(440.0, 320.0, shapes));
}

#[cfg(not(target_arch = "wasm32"))]
#[allow(dead_code)]
fn unused() -> fn(&mut PaintCx<'_>, Rect) {
    shapes
}
