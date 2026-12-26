use sagui::prelude::*;

pub fn view() -> impl View {
    let at = scroll_handle();
    let grid = virtual_grid(100_000usize, 92.0, 64.0, |i| {
        custom_paint(2000.0, 64.0, move |cx, area| {
            let theme = *cx.theme();
            let shade = 30 + (i * 37 % 90) as u8;
            cx.fill_rect(area, theme.colors.accent.with_alpha(shade));
            cx.draw_text(
                (i + 1).to_string(),
                Point::new(area.x0 + 8.0, area.y0 + 8.0),
                12.0,
                theme.colors.text,
            );
        })
    })
    .gap(6.0)
    .scroll_handle(at)
    .accessible_label("Tiles")
    .flex(1);
    col![text("100,000 tiles. Only those in view exist.").wrap().muted(), grid]
        .gap(12)
        .stretch()
        .padding(24)
}
