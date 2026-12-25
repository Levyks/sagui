use sagui::prelude::*;

pub fn view() -> impl View {
    let petals = signal(7.0);
    wrap_panel((
        custom_paint(200.0, 200.0, move |cx, area| {
            let color = cx.theme().colors.accent;
            let (middle, count) = (area.center(), petals.get());
            let mut line = PathGeometry::new().move_to(middle);
            for i in 0..=360 {
                let turn = f64::from(i).to_radians();
                let reach = 92.0 * (turn * count / 2.0).sin().abs();
                line = line.line_to(Point::new(
                    middle.x + reach * turn.cos(),
                    middle.y + reach * turn.sin(),
                ));
            }
            cx.fill_path(line.clone(), color.with_alpha(40));
            cx.stroke_path(line, color, StrokeStyle::solid(2.0));
        }),
        col![
            text("Petals"),
            slider(petals, 3.0, 14.0)
                .step(1.0)
                .width(180.0)
                .show_value(|v| format!("{v:.0}"))
                .accessible_label("Petals"),
        ]
        .gap(8),
    ))
    .gap(28)
    .align(Alignment::Center)
    .padding(24)
}
