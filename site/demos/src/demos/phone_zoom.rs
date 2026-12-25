use sagui::prelude::*;

/// Contour lines of an island that never was.
pub fn view() -> impl View {
    zoomable(custom_paint(4000.0, 4000.0, |cx, area| {
        let colors = cx.theme().colors;
        let (middle, size) = (area.center(), area.width().min(area.height()) / 2.1);
        for ring in 0..14 {
            let reach = size * (1.0 - f64::from(ring) / 15.0);
            let mut line = PathGeometry::new();
            for step in 0..=120 {
                let turn = f64::from(step) / 120.0 * std::f64::consts::TAU;
                let bend = 1.0
                    + 0.13 * (turn * 3.0 + f64::from(ring) * 0.25).sin()
                    + 0.06 * (turn * 5.0).cos();
                let at = Point::new(
                    middle.x + reach * bend * turn.cos() * 0.85,
                    middle.y + reach * bend * turn.sin(),
                );
                line = if step == 0 { line.move_to(at) } else { line.line_to(at) };
            }
            if ring % 4 == 0 {
                cx.fill_path(line.clone(), colors.success.with_alpha(28));
            }
            cx.stroke_path(
                line.close(),
                colors.success,
                StrokeStyle::solid(if ring % 4 == 0 { 2.0 } else { 1.0 }),
            );
        }
        cx.draw_text(
            "Ilha do Meio",
            Point::new(middle.x + 10.0, middle.y - 8.0),
            13.0,
            colors.text,
        );
        cx.fill_circle(middle, 3.0, colors.danger);
    }))
    .max_zoom(8.0)
    .accessible_label("Map of the island")
}
