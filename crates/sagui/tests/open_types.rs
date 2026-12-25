//! Types of sagui-core that may grow: outside it they are made with `new`, and a
//! match on one of them needs a `_` arm.

#![deny(unreachable_patterns)]

use sagui::core::event::{DragData, DragDropEffects, DragEvent, DropInfo};
use sagui::core::geometry::{Point, Rect};
use sagui::core::tree::{
    Anchor, Dismiss, NativeFocus, NativeHole, NativePlacement, PopupFocus, TooltipPlacement,
};

#[test]
fn they_are_made_with_new() {
    let mut placement = NativePlacement::new(Rect::new(0., 0., 20., 10.));
    placement.holes.push(NativeHole::new(Rect::ZERO, 4.));
    assert_eq!(placement.clip, placement.bounds);
    assert!(placement.visible && placement.input);

    let drag = DragEvent::new(Point::ZERO, DragData::new(7), DragDropEffects::COPY);
    assert_eq!(drag.allowed, drag.effect);
    assert_eq!(drag.data.get::<i32>().as_deref(), Some(&7));
    let info = DropInfo::new(Point::new(1., 2.), DragDropEffects::MOVE);
    assert_eq!(info.position.y, 2.);
}

#[allow(dead_code)]
fn open_enums(a: Anchor, f: NativeFocus, p: PopupFocus, d: Dismiss, t: TooltipPlacement) {
    match a {
        Anchor::Node(_) | Anchor::Rect(_) | Anchor::Point(_) => {}
        _ => {}
    }
    match f {
        NativeFocus::First | NativeFocus::Last | NativeFocus::Restore => {}
        _ => {}
    }
    match p {
        PopupFocus::KeepOwner | PopupFocus::MoveInside | PopupFocus::None => {}
        _ => {}
    }
    match d {
        Dismiss::Light | Dismiss::Escape | Dismiss::Manual => {}
        _ => {}
    }
    match t {
        TooltipPlacement::Bottom | TooltipPlacement::Top | TooltipPlacement::Left => {}
        TooltipPlacement::Right | TooltipPlacement::FollowCursor => {}
        _ => {}
    }
}
