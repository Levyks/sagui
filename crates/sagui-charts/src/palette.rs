//! Colours of the series. The theme has no chart colours, so the first series
//! takes its accent and the others a fixed set for light and for dark surfaces.

use sagui::prelude::{Color, Theme};

const LIGHT: [u32; 6] = [0xeb6834, 0x2a78d6, 0x4a3aa7, 0x1baf7a, 0xe87ba4, 0xeda100];
const DARK: [u32; 6] = [0xd95926, 0x3987e5, 0x9085e9, 0x199e70, 0xd55181, 0xc98500];

/// The colour a chart gives its series number `index`, for a legend of your own.
///
/// ```
/// use sagui::prelude::Theme;
/// let first = sagui_charts::series_color(&Theme::sagui(), 0);
/// assert_eq!(first, Theme::sagui().colors.accent_ink);
/// ```
pub fn series_color(theme: &Theme, index: usize) -> Color {
    let accent = theme.colors.accent_ink;
    if index == 0 {
        return accent;
    }
    let surface = theme.colors.surface;
    let dark = Theme::contrast(surface, Color::WHITE) > Theme::contrast(surface, Color::BLACK);
    let set = if dark { DARK } else { LIGHT };
    // Leave out what looks like the accent.
    let others: Vec<Color> = set
        .into_iter()
        .map(Color::from_hex)
        .filter(|&c| distance(c, accent) > 90 * 90)
        .collect();
    others[(index - 1) % others.len()]
}

fn distance(a: Color, b: Color) -> i32 {
    let d = |x: u8, y: u8| (i32::from(x) - i32::from(y)).pow(2);
    d(a.r, b.r) + d(a.g, b.g) + d(a.b, b.b)
}
