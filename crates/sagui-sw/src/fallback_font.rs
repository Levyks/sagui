//! Bitmap fallback drawing when no system or application font is available.
use sagui_core::{
    color::Color,
    render::text_service::{char_advance, glyph_rows},
};

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_fallback_text(
    pixmap: &mut tiny_skia::Pixmap,
    text: &str,
    x: f64,
    y: f64,
    font_size: f64,
    dpi_scale: f64,
    clip: (i32, i32, i32, i32),
    color: Color,
    italic: bool,
) {
    let adv_logical = char_advance(font_size);
    let px_size = (font_size * dpi_scale).max(7.0);
    let cell = ((adv_logical * dpi_scale) / 6.0).max(1.0).floor() as i32;
    let pw = pixmap.width() as i32;
    let (cx0, cy0, cx1, cy1) = clip;
    let pixels = pixmap.pixels_mut();
    let base_y = (y * dpi_scale + px_size * 0.14).round() as i32;

    let sr = color.r as u32;
    let sg = color.g as u32;
    let sb = color.b as u32;
    let sa = color.a as u32;

    for (idx, ch) in text.chars().enumerate() {
        let gx = ((x + idx as f64 * adv_logical) * dpi_scale).round() as i32;
        if gx >= cx1 {
            break;
        }
        let rows = glyph_rows(ch);
        for (ry, &mask) in rows.iter().enumerate() {
            if mask == 0 {
                continue;
            }
            // One pixel to the right for every five up.
            let lean = if italic {
                (6 - ry as i32) * cell / 5
            } else {
                0
            };
            for rx in 0..5 {
                if (mask & (1 << (4 - rx))) == 0 {
                    continue;
                }
                let px0 = gx + rx * cell + lean;
                let py0 = base_y + ry as i32 * cell;
                for dy in 0..cell {
                    let py = py0 + dy;
                    if py < cy0 || py >= cy1 {
                        continue;
                    }
                    let row_off = (py * pw) as usize;
                    for dx in 0..cell {
                        let px = px0 + dx;
                        if px < cx0 || px >= cx1 {
                            continue;
                        }
                        let dst = pixels[row_off + px as usize];
                        let inv_a = 255 - sa;
                        let out_r = (sr * sa + dst.red() as u32 * inv_a) / 255;
                        let out_g = (sg * sa + dst.green() as u32 * inv_a) / 255;
                        let out_b = (sb * sa + dst.blue() as u32 * inv_a) / 255;
                        let out_a = (sa + (dst.alpha() as u32 * inv_a) / 255).min(255);
                        if let Some(p) = tiny_skia::PremultipliedColorU8::from_rgba(
                            out_r.min(out_a) as u8,
                            out_g.min(out_a) as u8,
                            out_b.min(out_a) as u8,
                            out_a as u8,
                        ) {
                            pixels[row_off + px as usize] = p;
                        }
                    }
                }
            }
        }
    }
}
