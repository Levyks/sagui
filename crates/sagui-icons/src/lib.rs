//! Desktop icons from [Lucide](https://lucide.dev), for
//! [`Icon`] views and `PaintCx::draw_icon`.
//!
//! Each icon is a constant named after its Lucide name: `circle-check` is
//! [`CIRCLE_CHECK`]. Only the icons you name are linked into the program.
//!
//! The `catalog` feature adds `ALL`, a list of every icon with its name, for
//! pickers and galleries. Using `ALL` keeps every icon in the binary.
//!
//! The icon data is under the licenses in the `LICENSE-LUCIDE` file shipped
//! with this crate (ISC, and MIT for the icons that come from Feather). Include
//! that notice when you distribute a program that uses the icons.
//!
//! [`Icon`]: sagui_core::render::Icon

mod generated;
pub use generated::*;

#[cfg(test)]
mod tests {
    use sagui_core::geometry::Rect;
    use sagui_core::render::{PaintCx, RenderList};

    #[cfg(feature = "catalog")]
    #[test]
    fn every_icon_decodes_inside_its_square() {
        use sagui_core::render::{PathOp, RenderCommand};
        assert!(super::ALL.len() > 150);
        for &(name, icon) in super::ALL {
            let mut list = RenderList::new();
            PaintCx::new(&mut list, 1.0).draw_icon(
                icon,
                Rect::new(0.0, 0.0, 24.0, 24.0),
                sagui_core::color::Color::BLACK,
            );
            let [RenderCommand::StrokePath { path, .. }] = list.commands() else {
                panic!("{name}")
            };
            assert!(
                matches!(path.ops.first(), Some(PathOp::MoveTo(_))),
                "{name}"
            );
            let bounds = path.bounds();
            assert!(
                bounds.x0 >= -0.5 && bounds.y0 >= -0.5 && bounds.x1 <= 24.5 && bounds.y1 <= 24.5,
                "{name}: {bounds:?}"
            );
        }
    }

    #[test]
    fn save_draws_something() {
        let mut list = RenderList::new();
        PaintCx::new(&mut list, 1.0).draw_icon(
            super::SAVE,
            Rect::new(0.0, 0.0, 16.0, 16.0),
            sagui_core::color::Color::BLACK,
        );
        assert_eq!(list.len(), 1);
    }
}
