//! Italic text takes the room its last letter needs.
#![cfg(feature = "sw")]

use sagui::{
    core::{
        render::{Frame, FrameRenderer, RenderList},
        tree::UiTree,
    },
    prelude::*,
    sw::SoftwareRenderer,
};

const W: usize = 420;

/// The size of the root view and the last column it inked, on a white window.
fn ink(content: impl View) -> (f64, f64) {
    let mut tree = UiTree::new();
    let mut pixels = SoftwareRenderer::default();
    tree.set_text_measurer(pixels.text_measurer());
    let root = row![content].build(&mut tree);
    tree.set_root(root);
    tree.layout(Size::new(W as f64, 300.));
    let mut list = RenderList::new();
    tree.paint(&mut list);
    pixels
        .render(Frame {
            width: W as u32,
            height: 300,
            scale: 1.,
            clear: Color::WHITE,
            damage: None,
            list: &list,
        })
        .unwrap();
    let right = pixels
        .pixmap()
        .pixels()
        .iter()
        .enumerate()
        .filter(|(_, p)| p.green() < 128)
        .map(|(i, _)| i % W + 1)
        .max()
        .unwrap();
    let child = tree.children_of(root)[0];
    (tree.bounds(child).unwrap().x1, right as f64)
}

#[track_caller]
fn fits(content: impl View) {
    let (edge, right) = ink(content);
    assert!(right <= edge.ceil(), "ink to {right}, view ends at {edge}");
}

#[test]
fn the_last_letter_stays_inside_the_view() {
    for size in [13.5, 40.] {
        fits(label("Half a cliff").font_size(size).italic());
        fits(label("Half a cliff").font_size(size).bold().italic());
        fits(label("ffffff").font_size(size).monospace().italic());
        fits(text_block("Half a cliff").font_size(size).italic());
        fits(
            markup_text_block(vec![Run::new("Half a "), Run::new("cliff").italic()])
                .font_size(size),
        );
    }
}

#[test]
fn trimmed_and_wrapped_italic_lines_stay_inside_the_view() {
    let long = "Jeff will fill half of the tall shelf off the wall";
    for width in [90., 137., 201.] {
        fits(
            label(long)
                .font_size(24)
                .italic()
                .trimming(TextTrimming::CharacterEllipsis)
                .width(width),
        );
        fits(text_block(long).font_size(24).italic().wrap().width(width));
        fits(
            text_block(long)
                .font_size(24)
                .italic()
                .trimming(TextTrimming::CharacterEllipsis)
                .width(width),
        );
    }
}
