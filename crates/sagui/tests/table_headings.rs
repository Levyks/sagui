//! A heading is measured in the weight it is drawn in.
use sagui::{
    core::{
        render::{RenderCommand, RenderList, TextMeasurer},
        style::{FontSpec, FontWeight},
        tree::UiTree,
    },
    prelude::*,
};

/// Semibold text twice as wide as regular, as linked fonts can be.
struct Wide;

impl TextMeasurer for Wide {
    fn measure_text(&self, text: &str, font_size: f64) -> Size {
        Size::new(
            text.chars().count() as f64 * font_size * 0.5,
            font_size * 1.3,
        )
    }

    fn measure_text_styled(&self, text: &str, font_size: f64, font: &FontSpec) -> Size {
        let mut size = self.measure_text(text, font_size);
        if font.weight == FontWeight::Semibold {
            size.width *= 2.;
        }
        size
    }
}

#[test]
fn a_right_aligned_heading_stays_inside_its_column() {
    let mut tree = UiTree::new();
    tree.set_text_measurer(Wide);
    let rows = signal(vec![1u32]);
    let root = table(rows, |&n| n)
        .columns([Column::text("Name", |_: &u32| "x")
            .width(300.)
            .align(Alignment::End)])
        .build(&mut tree);
    tree.set_root(root);
    tree.layout(Size::new(300., 200.));
    let mut list = RenderList::new();
    tree.paint(&mut list);
    let right = list
        .commands()
        .iter()
        .find_map(|command| match command {
            RenderCommand::DrawText {
                text,
                origin,
                font_size,
                font,
                ..
            } if text == "Name" => {
                let width = Wide.measure_text_styled(text, *font_size, font).width;
                Some(origin.x + width)
            }
            _ => None,
        })
        .expect("the heading is drawn");
    assert!(right <= 300., "the heading ends at {right}");
}
