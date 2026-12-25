//! A frame that redraws only what changed looks like one drawn whole.
#![cfg(all(windows, feature = "offscreen"))]

use sagui_core::color::Color;
use sagui_core::geometry::{Point, Rect};
use sagui_core::render::{Damage, Frame, FrameRenderer, RenderCommand, RenderList};
use sagui_d2d::D2dRenderer;

/// Text on a panel, with a dot in two far corners.
fn scene(radius: f64, label: &str) -> RenderList {
    let dot = |x, y| RenderCommand::FillCircle {
        center: Point::new(x, y),
        radius,
        color: Color::from_hex(0x008000),
    };
    let mut list = RenderList::new();
    list.push(RenderCommand::PushClip(Rect::new(0., 0., 200., 100.)));
    list.push(RenderCommand::FillRect {
        rect: Rect::new(4., 4., 196., 96.),
        brush: Color::from_hex(0xdddddd).into(),
    });
    list.push(RenderCommand::DrawText {
        text: label.to_owned(),
        origin: Point::new(12., 12.),
        font_size: 14.,
        font: Default::default(),
        color: Color::from_hex(0x000000),
    });
    list.push(dot(14., 18.));
    list.push(dot(184.3, 80.7));
    list.push(RenderCommand::PopClip);
    list
}

fn draw(renderer: &mut D2dRenderer, list: &RenderList, scale: f64, damage: Option<Damage>) {
    let frame = Frame {
        width: (200. * scale) as u32,
        height: (100. * scale) as u32,
        scale,
        damage,
        clear: Color::WHITE,
        list,
    };
    renderer.render(frame).unwrap();
}

#[test]
fn changes_far_apart_match_a_whole_frame() {
    for scale in [1., 1.25, 1.5] {
        let size = ((200. * scale) as u32, (100. * scale) as u32);
        let mut kept = D2dRenderer::offscreen(size.0, size.1, None).unwrap();
        draw(&mut kept, &scene(8., "Online"), scale, None);
        let steps = [(5., "Online"), (7.3, "Online"), (3., "Gone"), (6., "Gone")];
        for (radius, label) in steps {
            let next = scene(radius, label);
            // The two dots and the text between them.
            let mut damage = Damage::from(Rect::new(4., 8., 24., 28.));
            damage.add(Rect::new(174., 70., 195., 91.));
            damage.add(Rect::new(11., 10., 90., 32.));
            draw(&mut kept, &next, scale, Some(damage));
            let mut whole = D2dRenderer::offscreen(size.0, size.1, None).unwrap();
            draw(&mut whole, &next, scale, None);
            assert!(
                kept.pixels_bgra() == whole.pixels_bgra(),
                "{radius} {label} at {scale}"
            );
        }
    }
}

#[test]
fn nothing_outside_the_damage_is_cleared() {
    let mut kept = D2dRenderer::offscreen(200, 100, None).unwrap();
    draw(&mut kept, &scene(8., "Online"), 1., None);
    let before = kept.pixels_bgra();
    // Only the damage is cleared, whatever the list holds.
    let empty = RenderList::new();
    draw(
        &mut kept,
        &empty,
        1.,
        Some(Rect::new(0., 0., 10., 10.).into()),
    );
    let after = kept.pixels_bgra();
    assert_eq!(after[..4], [255, 255, 255, 255]);
    let last = before.len() - 200 * 4 * 20;
    assert!(before[last..] == after[last..]);
}
