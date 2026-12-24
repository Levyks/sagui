//! The CPU fallback which wgpu uses for paths, checked against
//! tiny-skia at the usual Windows scales.
use sagui_core::{
    color::Color,
    render::{Frame, FrameRenderer, RenderCommand as Cmd, RenderList},
};
use sagui_sw::SoftwareRenderer;

#[path = "support/shapes.rs"]
mod support;
use support::{SIDE, shapes};

#[test]
fn fallback_coverage_matches_tiny_skia() {
    let mut failures = Vec::new();
    for scale in [1., 1.25, 1.5, 2.] {
        let side = (SIDE * scale) as u32;
        for (name, cmd) in shapes() {
            let mut list = RenderList::new();
            list.push(cmd.clone());
            let mut sw = SoftwareRenderer::new(None);
            sw.render(Frame {
                width: side,
                height: side,
                scale,
                clear: Color::BLACK,
                damage: None,
                list: &list,
            })
            .unwrap();
            let Some(Cmd::DrawImage { rect, image }) = cmd.raster_fallback(side, side, scale)
            else {
                panic!("{name} was not lowered");
            };
            let (x0, y0) = (
                (rect.x0 * scale).round() as usize,
                (rect.y0 * scale).round() as usize,
            );
            let mut lowered = vec![0f64; (side * side) as usize];
            for y in 0..image.height as usize {
                for x in 0..image.width as usize {
                    let px = &image.rgba[(y * image.width as usize + x) * 4..][..4];
                    lowered[(y0 + y) * side as usize + x0 + x] =
                        f64::from(px[0]) * f64::from(px[3]) / 255.;
                }
            }
            let (mut worst, mut total, mut ink) = (0f64, 0f64, 0f64);
            for (i, native) in sw.pixmap().data().chunks(4).enumerate() {
                let native = f64::from(native[0]);
                let diff = (native - lowered[i]).abs();
                worst = worst.max(diff);
                total += diff;
                ink += native;
            }
            // Antialiasing differs on edge pixels only: no pixel may flip, and
            // the whole shape may not gain or lose weight.
            if worst > 100. || total > ink * 0.1 {
                failures.push(format!(
                    "{name} @{scale}: worst {worst:.0}, mean error {:.3}",
                    total / ink
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
