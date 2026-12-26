use sagui::prelude::*;

/// A sunset, computed. A PNG or JPEG file is decoded with a crate such as `image`.
fn sunset(width: u32, height: u32) -> ImageData {
    let mut pixels = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let (dx, dy) = (f64::from(x) - f64::from(width) / 2.0, f64::from(y) - f64::from(height) * 0.6);
            let down = f64::from(y) / f64::from(height);
            let sun = dx.hypot(dy) < f64::from(height) * 0.22;
            pixels.extend(if sun {
                [255, 226, 150, 255]
            } else {
                [(70.0 + 180.0 * down) as u8, (50.0 + 80.0 * down) as u8, (120.0 - 30.0 * down) as u8, 255]
            });
        }
    }
    ImageData::from_rgba(width, height, pixels)
}

pub fn view() -> impl View {
    let fit = signal(ImageFit::Contain);
    col![
        segmented(
            [ImageFit::Contain, ImageFit::Cover, ImageFit::Fill],
            fit,
        )
        .label(|fit| match fit {
            ImageFit::Contain => "Contain",
            ImageFit::Cover => "Cover",
            _ => "Fill",
        })
        .accessible_label("How it fits"),
        image_view(sunset(320, 160))
            .fit(fit)
            .bordered()
            .size(200.0, 180.0)
            .accessible_label("A sunset"),
    ]
    .gap(14)
    .padding(24)
}
