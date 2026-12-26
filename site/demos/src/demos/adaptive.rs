use sagui::prelude::*;

pub fn view() -> impl View {
    let share = signal(0.72);
    let photo = || {
        custom_paint(180.0, 110.0, |cx, area| {
            let accent = cx.theme().colors.accent;
            cx.fill_rect(area, accent.with_alpha(60));
            cx.fill_circle(Point::new(area.x1 - 40.0, area.y0 + 34.0), 14.0, accent);
        })
    };
    let words = || {
        col![
            text("Lighthouse road").heading(),
            text("Eleven kilometres along the coast, best in the morning.")
                .wrap()
                .muted(),
        ]
        .gap(6)
    };
    hsplitter(
        share,
        breakpoints(move || col![photo(), words()].gap(14).padding(20).stretch())
            .at(400.0, move || row![photo(), words().flex(1)].gap(18).padding(20)),
        col![text("Drag the bar").wrap().muted()].padding(20),
    )
}
