use sagui::prelude::*;
use sagui_extras::{HexHighlight, HexSelection, hex_view};

pub fn view() -> impl View {
    // A small picture: its header, then its pixels.
    let mut bytes = b"BM\x46\x00\x00\x00\x00\x00\x00\x00\x36\x00\x00\x00".to_vec();
    bytes.extend((0..400u32).map(|n| (n * 37 % 251) as u8));
    let selection = signal(None::<HexSelection>);
    col![
        hex_view(bytes)
            .highlights(vec![
                HexHighlight::new(0..2, BadgeTone::Accent).label("Kind of file"),
                HexHighlight::new(2..6, BadgeTone::Success).label("Size"),
                HexHighlight::new(10..14, BadgeTone::Warning).label("Where the pixels start"),
            ])
            .selection(selection)
            .flex(1),
        text(move || match selection.get() {
            Some(s) => format!("{} bytes selected, from {}", s.range().len(), s.range().start),
            None => "Nothing selected".to_owned(),
        })
        .muted(),
    ]
    .gap(12)
    .stretch()
    .padding(24)
}
