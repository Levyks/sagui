use sagui::prelude::*;

pub fn view() -> impl View {
    let ink = signal(Color::rgb(0x2F, 0x6F, 0x5E));
    col![
        wrap_panel((
            color_picker(ink)
                .swatches([0x2F6F5E, 0xB4691A, 0x674ACD, 0xA63D40, 0x25506B].map(
                    |c: u32| { Color::rgb((c >> 16) as u8, (c >> 8) as u8, c as u8) }
                ))
                .accessible_label("Ink")
                .width(150.0),
            custom_paint(180.0, 40.0, move |cx, area| {
                cx.fill_rect(area, ink.get());
            }),
        ))
        .gap(16)
        .align(Alignment::Center)
    ]
    .padding(24)
}
