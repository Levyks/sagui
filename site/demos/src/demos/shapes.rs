use sagui::prelude::*;

pub fn view() -> impl View {
    let violet = Color::from_hex(0x674ACD);
    let wave = PathGeometry::new().move_to(Point::new(0.0, 30.0)).cubic_to(
        Point::new(30.0, -20.0),
        Point::new(50.0, 80.0),
        Point::new(80.0, 30.0),
    );
    col![
        wrap_panel((
            shape_rect(80.0, 60.0).radius(10.0).fill(violet),
            shape_ellipse(60.0, 60.0).fill(Color::from_hex(0x1D9A6C)),
            shape_line(Point::new(0.0, 60.0), Point::new(60.0, 0.0)).stroke(violet, StrokeStyle::solid(3.0)),
            path_shape(wave).stroke(Color::from_hex(0xD9662B), StrokeStyle::solid(3.0)),
        ))
        .gap(24),
        hseparator(),
        text("A line between two parts of a page").muted(),
    ]
    .gap(18)
    .stretch()
    .padding(24)
}
