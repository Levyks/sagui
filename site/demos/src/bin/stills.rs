//! Draws every demo to `public/stills`, light and dark, with the renderer and
//! the font the browser uses, so that a page has a picture until its demo runs.
use sagui::{
    headless::TestApp,
    sw::{FontData, SoftwareRenderer},
};

fn main() {
    let out = std::env::args().nth(1).expect("the output folder");
    let sizes = include_str!("../../sizes.txt");
    let font = include_bytes!("../../../../tests/consumer/fonts/Inter-Regular.ttf");
    let mono = include_bytes!("../../fonts/CommitMono-Regular.ttf");
    for line in sizes.lines().filter(|l| !l.trim().is_empty()) {
        let mut parts = line.split_whitespace();
        let name = parts.next().unwrap();
        let mut number = || parts.next().unwrap().parse::<f64>().unwrap();
        let (width, height) = (number(), number());
        let font: &[u8] = if parts.next() == Some("mono") { mono } else { font };
        let Some((_, build)) = sagui_site_demos::DEMOS.iter().find(|(id, _)| *id == name) else {
            eprintln!("{name} is in sizes.txt but is not a demo");
            continue;
        };
        for dark in [false, true] {
            let font = FontData::from_bytes(font.to_vec()).unwrap();
            let ui = TestApp::builder()
                .size(width, height)
                .scale(2.0)
                .theme(sagui_site_demos::theme(false, dark, 0, -1.0, 0))
                .software(SoftwareRenderer::pinned(font))
                .mount(*build);
            let mode = if dark { "dark" } else { "light" };
            ui.save_png(format!("{out}/{name}-{mode}.png")).unwrap();
        }
    }
}
